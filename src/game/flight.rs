//! Additional camera-local witnesses for the normal vote/merge pipeline.
//! Times are capture milliseconds, distances are in image heights.
use super::{Sample, View};

// 9.81 m/s² for a radius of roughly 7 cm, in ball radii per ms².
const GRAVITY: f64 = 0.00014;

impl View {
    // Measure lateral travel in radii of the larger endpoint, so a close
    // pass towards the lens doesn't get exaggerated. Endpoints alone can
    // belong to different blue objects. Require actual motion along the
    // chord, a rise above it and support on both sides of any occlusion.
    pub(super) fn pass_width(&self, from: Sample, to: Sample) -> f64 {
        let duration = to.t - from.t;
        let radius = from.r.max(to.r);
        let dx = to.x - from.x;
        let width = dx.abs() / radius;
        if !(600.0..=1450.).contains(&duration)
            || from.confidence.min(to.confidence) < 0.5
            || from.r.min(to.r) < 0.42 * radius
            || width < 7.
        {
            return 0.;
        }
        let mut last = from;
        let mut steps = 0;
        let mut ascent = 0;
        let mut descent = 0;
        let mut gap = 0.0_f64;
        let mut height = 0.0_f64;
        for &p in self.path.iter().filter(|p| p.t > from.t && p.t <= to.t) {
            let f = (p.t - from.t) / duration;
            let x = (p.x - from.x) * dx.signum() / radius;
            let y = (from.y + (to.y - from.y) * f - p.y) / radius;
            let step = (p.x - last.x) * dx.signum() / radius;
            if step < -1.5
                || (x - f * width).abs() > 1.75 + 0.15 * width
                || y < -1.5
                || !(0.33..=1.6).contains(&(p.r / radius))
            {
                return 0.;
            }
            gap = gap.max(p.t - last.t);
            height = height.max(y);
            if step > 0.3 {
                steps += 1;
                if f < 0.5 && last.y - p.y > 0.15 * radius {
                    ascent += 1;
                }
                if f > 0.5 && p.y - last.y > 0.15 * radius {
                    descent += 1;
                }
            }
            last = p;
        }
        let tracked = gap <= 230. || (gap < duration * 0.68 && ascent >= 3 && descent >= 3);
        if tracked && height > 2. && steps >= 4 {
            width
        } else {
            0.
        }
    }

    // At the top edge of the frame a header may only show a few ball
    // radii of travel. Check two measured flight legs next to a fresh
    // face landmark instead of lowering the general reversal threshold.
    pub(super) fn short_header(&self, p: Sample, contact: super::Contact) -> bool {
        if contact.part != "face"
            || contact.distance > 0.72
            || (p.t - contact.pose_time).abs() > 110.
            || p.confidence < 0.65
            || p.y > 0.4
        {
            return false;
        }
        let Some(i) = self.path.iter().position(|q| q.t == p.t) else {
            return false;
        };
        let leg = |j: usize| {
            let q = self.path[j];
            let elapsed = (q.t - p.t).abs();
            (50.0..=140.).contains(&elapsed)
                && p.y - q.y > p.r * (0.014 * elapsed).max(1.)
                && self.flight_leg(i.min(j), i.max(j), p.r)
        };
        (0..i)
            .rev()
            .take_while(|&j| p.t - self.path[j].t <= 140.)
            .any(leg)
            && (i + 1..self.path.len())
                .take_while(|&j| self.path[j].t - p.t <= 140.)
                .any(leg)
    }

    // A side camera can witness a pass even when it loses the ball
    // behind the receiver. Require sustained lateral motion before the
    // gap and two matching observations as the ball emerges. Never let
    // a lone reappearance, an unrelated patch or a vertical toss vote.
    pub(super) fn crossed_to_receiver(&self, from: Sample, t: f64) -> bool {
        let dt = t - from.t;
        if !(500.0..=1500.).contains(&dt) || from.confidence < 0.6 {
            return false;
        }
        let mut after = self.path.iter().filter(|q| q.t >= t && q.t - t < 300.);
        let (Some(a), Some(b)) = (after.next(), after.next()) else {
            return false;
        };
        let radius = from.r.max(a.r).max(b.r);
        let dx = a.x - from.x;
        if a.t - t > 200.
            || a.confidence.min(b.confidence) < 0.6
            || from.r.min(a.r).min(b.r) < radius * 0.68
            || !a.connects(*b)
            || dx.abs() < 16. * radius
            || (b.x - a.x) * dx <= 0.
        {
            return false;
        }
        let mut measured = 0;
        let mut last = from;
        for &q in self.path.iter().filter(|q| q.t > from.t && q.t < t) {
            if !last.connects(q) || (q.x - last.x) * dx.signum() < -1.5 * radius {
                return false;
            }
            if (q.x - last.x) * dx.signum() > 0.5 * radius {
                measured += 1;
            }
            last = q;
        }
        measured >= 3
            && last.t - from.t >= dt * 0.5
            && (last.x - from.x) * dx.signum() > 8. * radius
            && (last.x - from.x).abs() <= dx.abs() + radius
    }

    // A normal apex also changes direction. Compare the incoming and
    // outgoing slopes to the change expected from gravity alone, and
    // demand several connected positions on each leg of the reversal.
    pub(super) fn upper_turn(&mut self) -> Option<f64> {
        let last = *self.path.back()?;
        let n = self.path.len();
        if n < 5 || self.last_top.is_some_and(|t| last.t - t < 550.) {
            return None;
        }
        for i in (2..n - 2).rev() {
            let top = self.path[i];
            let lag = last.t - top.t;
            if lag > 180. || top.t < self.track_start {
                break;
            }
            if lag < 55.
                || top.y > 0.6
                || top.confidence < 0.62
                || top.y >= self.path[i - 1].y
                || top.y > self.path[i + 1].y
            {
                continue;
            }
            let Some(j) = (0..i - 1).rev().find(|&j| top.t - self.path[j].t >= 95.) else {
                continue;
            };
            let first = self.path[j];
            let lead = top.t - first.t;
            let r = (first.r + 2. * top.r + last.r) / 4.;
            let up = (first.y - top.y) / (r * lead);
            let down = (last.y - top.y) / (r * lag);
            if lead > 180.
                || first.t < self.track_start
                || up.min(down) < 0.011
                || up + down - GRAVITY * (lead + lag) * 0.5 < 0.015
                || !self.flight_leg(j, i, r)
                || !self.flight_leg(i, n - 1, r)
            {
                continue;
            }
            self.last_top = Some(top.t);
            return Some(top.t);
        }
        None
    }

    // Some views include a lot of ceiling. A nearby player of
    // comparable depth can establish the overhead region there.
    pub(super) fn above_head(&self, top: Sample) -> bool {
        top.y < 5. * top.r
            || self.poses.iter().any(|pose| {
                (pose.t - top.t).abs() <= 200.
                    && pose.people.iter().any(|player| {
                        let pts = &player.landmarks;
                        if pts.len() != 33
                            || [11, 12, 23, 24].iter().any(|&i| pts[i].visibility < 0.5)
                        {
                            return false;
                        }
                        let x = (pts[11].x + pts[12].x) * 0.5 * self.aspect;
                        let y = (pts[11].y + pts[12].y) * 0.5;
                        let scale = (pts[23].y + pts[24].y) * 0.5 - y;
                        (3.8..13.).contains(&(scale / top.r))
                            && (x - top.x).abs() < 3. * scale
                            && top.y < y - 0.9 * scale
                    })
            })
    }

    // A weak camera can switch between two blue targets at the top
    // of a pass. Another camera following the same flight continuously
    // across the candidate provides a strong negative witness.
    pub(super) fn passing_over(&self, moment: f64) -> bool {
        let Some(mid) = self.point(moment, 50.) else {
            return false;
        };
        if mid.y > 0.40 {
            return false;
        }
        let arc = self.path.iter().filter(|p| (p.t - moment).abs() <= 180.);
        let Some(a) = arc.clone().next() else {
            return false;
        };
        let Some(b) = arc.clone().next_back() else {
            return false;
        };
        let sign = (b.x - a.x).signum();
        if moment - a.t < 100.
            || b.t - moment < 100.
            || (mid.x - a.x) * sign < 1.5 * mid.r
            || (b.x - mid.x) * sign < 1.5 * mid.r
        {
            return false;
        }
        let fraction = |t: f64| (t - a.t) / (b.t - a.t);
        let chord = |t: f64| a.y + fraction(t) * (b.y - a.y);
        if chord(mid.t) - mid.y < 0.5 * mid.r {
            return false;
        }
        let mut last = *a;
        let mut samples = 0;
        for &p in arc {
            if !last.connects(p)
                || (p.x - last.x) * sign < -0.3 * mid.r
                || (p.x - a.x - fraction(p.t) * (b.x - a.x)).abs() > 1.5 * mid.r
                || p.y > chord(p.t) + 0.4 * mid.r
                || p.r.min(mid.r) < 0.6 * p.r.max(mid.r)
            {
                return false;
            }
            samples += 1;
            last = p;
        }
        samples >= 5
    }

    // A pass toward the camera can span only a few radii in x.
    // Require a coherent change in apparent depth over the whole flight:
    // one truncated or blurred detection next to a shoe is insufficient.
    pub(super) fn depth_pass(&self, a: Sample, b: Sample) -> bool {
        let span = b.t - a.t;
        if !(450.0..=1500.).contains(&span)
            || a.r.min(b.r) > 0.65 * a.r.max(b.r)
            || (a.x - b.x).abs() < 4. * a.r.max(b.r)
        {
            return false;
        }
        let mut last = a;
        let mut bands: [Vec<f64>; 3] = Default::default();
        for &p in self.path.iter().filter(|p| p.t >= a.t && p.t <= b.t) {
            if !last.connects(p) {
                return false;
            }
            let bin = (((p.t - a.t) / span * 3.) as usize).min(2);
            bands[bin].push(p.r);
            last = p;
        }
        if bands.iter().any(|v| v.len() < 3) {
            return false;
        }
        let [first, mid, end] = bands.map(|mut v| {
            let at = v.len() / 2;
            *v.select_nth_unstable_by(at, f64::total_cmp).1
        });
        let (small, large) = (first.min(end), first.max(end));
        small < 0.66 * large
            && mid > small * 1.1
            && mid < large * 0.9
            && (a.r - b.r) * (first - end) > 0.
    }

    pub(super) fn recovered_turn(&self, now: Sample) -> Option<f64> {
        let n = self.path.len();
        if n < 5 || self.poses.is_empty() {
            return None;
        }
        for i in (2..n - 2).rev() {
            let p = self.path[i];
            let lag = now.t - p.t;
            if lag > 195. || self.path[i - 2].t < self.track_start {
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
                confidence: b.confidence.min(c.confidence),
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
        Sample {
            t,
            x,
            y,
            r: 0.02,
            confidence: 1.,
        }
    }

    #[test]
    fn a_pass_needs_measured_travel_on_both_sides_of_an_occlusion() {
        let mut view = View::default();
        for i in 0..=20 {
            let f = f64::from(i) / 20.;
            view.path
                .push_back(at(1000. * f, 0.7 - 0.4 * f, 0.65 - 0.8 * f * (1. - f)));
        }
        let from = view.path[0];
        let to = view.path[20];
        assert!((view.pass_width(from, to) - 20.).abs() < 1e-6);
        let mid = view.path[10];
        view.path[10].x = 0.12;
        assert_eq!(view.pass_width(from, to), 0.);
        view.path[10] = mid;
        view.path[10].r *= 2.;
        assert_eq!(view.pass_width(from, to), 0.);
        view.path.drain(6..15);
        assert!((view.pass_width(from, to) - 20.).abs() < 1e-6);
        view.path.drain(2..6);
        assert_eq!(view.pass_width(from, to), 0.);
    }

    #[test]
    fn a_gap_alone_cannot_prove_a_cross_camera_pass() {
        let mut view = View::default();
        let from = at(0., 0.8, 0.3);
        for dt in [0., 100., 200., 300., 400., 500., 600., 1100., 1180.] {
            view.path.push_back(at(dt, 0.8 - 0.0004 * dt, 0.3));
        }
        assert!(view.crossed_to_receiver(from, 1000.));
        view.path.back_mut().unwrap().x = 0.38;
        assert!(!view.crossed_to_receiver(from, 1000.));
        view.path.pop_back();
        assert!(!view.crossed_to_receiver(from, 1000.));
        view.path.push_back(at(1180., 0.32, 0.3));
        view.path[3].x = 0.1;
        assert!(!view.crossed_to_receiver(from, 1000.));
    }

    #[test]
    fn interrupted_or_stationary_tracks_cannot_veto_a_turn() {
        let mut v = View::default();
        for i in -4..=4 {
            let dt = f64::from(i) * 40.;
            v.path
                .push_back(at(500. + dt, 0.5 + 0.0007 * dt, 0.2 + 0.000002 * dt * dt));
        }
        assert!(v.passing_over(500.));
        v.path[4].y = 0.37;
        assert!(!v.passing_over(500.));
        v.path[4].y = 0.2;
        v.path[4].x = 0.65;
        assert!(!v.passing_over(500.));
        for p in &mut v.path {
            p.x = 0.2;
        }
        assert!(!v.passing_over(500.));
    }

    #[test]
    fn depth_requires_a_sustained_scale_change_in_a_connected_flight() {
        let mut v = View::default();
        for i in 0..=18 {
            let t = f64::from(i) * 50.;
            v.path.push_back(Sample {
                r: 0.018 + t * 0.000025,
                ..at(t, 0.3 + 0.00025 * t, 0.52)
            });
        }
        let (a, b) = (v.path[0], v.path[18]);
        assert!(v.depth_pass(a, b));
        let mut gap = v.path.clone();
        gap.drain(6..12);
        for p in v.path.iter_mut().take(18) {
            p.r = a.r;
        }
        assert!(!v.depth_pass(a, b), "one blurred endpoint is insufficient");
        v.path = gap;
        assert!(!v.depth_pass(a, b), "never infer depth through a long gap");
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
