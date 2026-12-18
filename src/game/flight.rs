//! Additional camera-local witnesses for the normal vote/merge pipeline.
//! Times are capture milliseconds, distances are in image heights.
use super::{Sample, View};

// 9.81 m/s² for a radius of roughly 7 cm, in ball radii per ms².
const GRAVITY: f64 = 0.00014;

impl View {
    pub(super) fn recovered_turn(&self, now: Sample) -> Option<f64> {
        let n = self.path.len();
        if n < 5 || self.poses.is_empty() {
            return None;
        }
        for i in (2..n - 2).rev() {
            let p = self.path[i];
            let lag = now.t - p.t;
            if lag > 195. {
                break;
            }
            if lag < 68. {
                continue;
            }
            if self.deflection(i, n - 1) && !self.alternating(p.t) {
                return Some(p.t);
            }
        }
        None
    }

    // At decision time the ordinary vertical-arc test cannot see across
    // the gap. Recheck the same measured sample with the later pose data.
    pub(super) fn confirms_turn(&self, t: f64) -> bool {
        let Some(i) = self.path.iter().position(|p| p.t == t) else {
            return false;
        };
        i >= 2
            && !self.alternating(t)
            && (i + 2..self.path.len())
                .take_while(|&j| self.path[j].t - t <= 195.)
                .any(|j| self.path[j].t - t >= 68. && self.deflection(i, j))
    }

    fn deflection(&self, i: usize, end: usize) -> bool {
        let c = self.path[i];
        let b = self.path[i - 1];
        let d = self.path[end];
        let gap = c.t - b.t;
        if c.y > 0.82 || d.distance(c) < 1.4 * c.r {
            return false;
        }
        let hidden = gap >= 150.;
        let start = if hidden { i - 1 } else { i };
        let Some(j) = (0..start)
            .rev()
            .find(|&j| self.path[start].t - self.path[j].t >= 95.)
        else {
            return false;
        };
        let a = self.path[j];
        let b = self.path[start];
        let r = (b.r + c.r) * 0.5;
        let (before, after) = (b.t - a.t, d.t - c.t);
        if before > 210. || gap > 490. || a.distance(b) < 1.5 * r || r <= 0. {
            return false;
        }
        let (dx, dy) = ((b.x - a.x) / before, (b.y - a.y) / before);
        let (ex, ey) = ((d.x - c.x) / after, (d.y - c.y) / after);
        let side = dx * ex < 0. && (dx - ex).abs() > 0.024 * r;
        // A soft header can also redirect a near-vertical approach sideways.
        let glance =
            dy > 0.014 * r && dx.abs() < 0.007 * r && ex.abs() > 0.016 * r && ey.abs() < 0.009 * r;
        if !hidden && (!side && !glance || dx * ex + dy * ey > 0.25 * dx.hypot(dy) * ex.hypot(ey)) {
            return false;
        }
        let g = GRAVITY * r;
        let down = dy + 0.5 * g * before;
        let up = -ey + 0.5 * g * after;
        // Compare both ballistic legs at the same instant. Gravity cancels
        // in their difference, so closest approach has a linear solution.
        let impact = if hidden {
            let (vx, vy) = (dx - ex, down + up + g * gap);
            let (x, y) = (c.x - b.x - ex * gap, c.y - b.y + gap * (up + 0.5 * g * gap));
            if vy < 0.04 * r && !side {
                return false;
            }
            let t = (x * vx + y * vy) / (vx * vx + vy * vy);
            let travel = gap - t;
            if !(-15.0..=195.).contains(&travel)
                || t < 0.
                || (x - vx * t).hypot(y - vy * t) > 2.5 * r
                || (!side && (down + g * t < 0.012 * r || up + g * travel < 0.012 * r))
            {
                return false;
            }
            Sample {
                t: b.t + t,
                x: b.x + dx * t,
                y: b.y + t * (down + 0.5 * g * t),
                r,
            }
        } else {
            c
        };
        if !(0.0..=self.aspect).contains(&impact.x) || !(0.0..=0.83).contains(&impact.y) {
            return false;
        }
        // Demand a coherent approach and departure. Two patches, or one
        // isolated outlier surrounded by frozen frames, are not a pass.
        if !self.flight_leg(j, start, r) || !self.flight_leg(i, end, r) {
            return false;
        }
        let (Some(body), ground) = self.contact(impact) else {
            return false;
        };
        if hidden
            && !self
                .contact(c)
                .0
                .is_some_and(|s| s.id == body.id && s.distance < 1.35 && s.part != "hand")
        {
            return false;
        }
        body.distance <= 1.25
            && !matches!(body.part, "hand" | "player")
            && (body.raised || matches!(body.part, "face" | "body"))
            && ground.is_none_or(|y| y - impact.y > 1.6 * r)
            && self.poses.iter().any(|pose| {
                (pose.t - impact.t).abs() < 160. && pose.people.iter().any(|p| p.id == body.id)
            })
    }

    fn flight_leg(&self, start: usize, end: usize, r: f64) -> bool {
        let (a, b) = (self.path[start], self.path[end]);
        let mut steps = 0;
        for j in start + 1..=end {
            let (p, q) = (self.path[j - 1], self.path[j]);
            if !p.connects(q) || (p.r - r).abs() > 0.43 * r || (q.r - r).abs() > 0.43 * r {
                return false;
            }
            let f = (q.t - a.t) / (b.t - a.t);
            let x = a.x + f * (b.x - a.x);
            let y = a.y + f * (b.y - a.y) - 0.5 * GRAVITY * r * (q.t - a.t) * (b.t - q.t);
            if (q.x - x).hypot(q.y - y) > r {
                return false;
            }
            if q.distance(p) > 0.42 * r {
                steps += 1;
            }
        }
        steps >= 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Pose;
    use crate::packets::{Player, Point};

    fn at(t: f64, x: f64, y: f64) -> Sample {
        Sample { t, x, y, r: 0.02 }
    }

    fn view(t: f64) -> View {
        let mut landmarks = vec![
            Point {
                x: 0.,
                y: 0.,
                visibility: 0.,
                z: None
            };
            33
        ];
        for (i, x, y) in [
            (0, 0.6, 0.245),
            (11, 0.52, 0.34),
            (12, 0.6, 0.34),
            (23, 0.56, 0.53),
            (24, 0.56, 0.53),
            (25, 0.62, 0.64),
            (27, 0.64, 0.73),
            (28, 0.45, 0.89),
        ] {
            landmarks[i] = Point {
                x,
                y,
                visibility: 1.,
                z: None,
            };
        }
        let actor = Player {
            id: 1,
            landmarks,
            shirt: None,
            appearance: None,
        };
        View {
            aspect: 1.,
            poses: [Pose {
                t,
                people: vec![actor],
            }]
            .into(),
            ..View::default()
        }
    }

    #[test]
    fn shallow_glancing_header_needs_a_matching_pose() {
        let mut v = view(100.);
        v.path = [
            at(0., 0.51, 0.188),
            at(50., 0.555, 0.212),
            at(100., 0.6, 0.245),
            at(135., 0.56, 0.23),
            at(175., 0.51, 0.225),
        ]
        .into();
        let now = *v.path.back().unwrap();
        assert_eq!(v.reversal(now), None);
        assert_eq!(v.recovered_turn(now), Some(100.));
        assert!(v.confirms_turn(100.));
        v.poses.clear();
        assert_eq!(v.recovered_turn(now), None);
        assert!(!v.confirms_turn(100.));
    }

    #[test]
    fn occluded_knee_uses_first_real_sample_after_the_gap() {
        let mut v = view(210.);
        // Incoming and outgoing arcs would meet the knee at 210 ms.
        for t in [0., 50., 100., 300., 350., 400.] {
            let dt = f64::abs(t - 210.);
            v.path.push_back(at(
                t,
                0.62 - 0.0005 * dt,
                0.64 - 0.0009 * dt + 0.5 * GRAVITY * 0.02 * dt * dt,
            ));
        }
        assert_eq!(v.recovered_turn(v.path[5]), Some(300.));
        assert!(!v.confirms_turn(210.));
        for q in v.path.iter_mut().skip(3) {
            q.x -= 0.23;
        }
        assert_eq!(v.recovered_turn(v.path[5]), None);
    }

    #[test]
    fn frozen_targets_and_a_free_flight_apex_are_not_deflections() {
        let mut v = view(100.);
        for (i, x) in [0.52, 0.52, 0.6, 0.6, 0.52, 0.52, 0.6]
            .into_iter()
            .enumerate()
        {
            let p = at(i as f64 * 40., x, 0.245);
            v.path.push_back(p);
            assert_eq!(v.recovered_turn(p), None);
        }
        v.path.clear();
        for t in [0., 50., 100., 150., 200.] {
            let p = at(
                t,
                0.52 + 0.0008 * t,
                0.245 + 0.5 * GRAVITY * 0.02 * (t - 100.) * (t - 100.),
            );
            v.path.push_back(p);
            assert_eq!(v.recovered_turn(p), None);
        }
    }
}
