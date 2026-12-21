//! Native referee. All decisions use capture times (milliseconds on the
//! laptop clock). Coordinates inside a view are in units of image height.
use crate::packets::{Ball, Observation, Player, Stamp};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};

const MERGE: f64 = 205.;
const DECIDE: f64 = 340.;
const MAX_POSE_WAIT: f64 = 455.;
const LOST: f64 = 3000.;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Call {
    pub time: f64,
    pub kind: &'static str,
    pub evidence: &'static str,
    pub views: usize,
    pub score: u32,
    pub effect: Option<&'static str>,
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f64,
    x: f64,
    y: f64,
    r: f64,
    confidence: f64,
}
impl Sample {
    fn distance(self, b: Self) -> f64 {
        (self.x - b.x).hypot(self.y - b.y)
    }
    fn connects(self, b: Self) -> bool {
        let size = self.r.max(b.r);
        let dt = (self.t - b.t).abs();
        dt <= 210. && self.r.min(b.r) >= size * 0.53 && self.distance(b) < size * (2.5 + 0.125 * dt)
    }
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    id: i64,
    x: f64,
    scale: f64,
    part: &'static str,
    distance: f64,
    raised: bool,
    pose_time: f64,
    raised_palm: bool,
    shirt: Option<[f64; 3]>,
}

impl Contact {
    fn palm_at(self, p: Sample) -> bool {
        self.raised_palm && (self.pose_time - p.t).abs() <= 95. && p.confidence >= 0.62
    }

    fn shirt_distance(self, other: Self) -> Option<f64> {
        let a = self.shirt?;
        let b = other.shirt?;
        let sa = a.iter().sum::<f64>();
        let sb = b.iter().sum::<f64>();
        if sa.min(sb) < 90. {
            return None;
        }
        Some(
            (0..3)
                .map(|i| (a[i] / sa - b[i] / sb).powi(2))
                .sum::<f64>()
                .sqrt(),
        )
    }
}
struct Pose {
    t: f64,
    people: Vec<Player>,
}
#[derive(Default)]
struct View {
    geometry: (u16, u16, u64),
    aspect: f64,
    frame: f64,
    path: VecDeque<Sample>,
    poses: VecDeque<Pose>,
    last_report: Option<f64>,
    track_start: f64,
    last_top: Option<f64>,
}
#[derive(Default, Debug)]
struct Arc {
    fall: f64,
    rise: f64,
    span: f64,
    turned: bool,
    steps: usize,
    near: bool,
    low: bool,
    floor: bool,
    matched: (f64, f64),
    clipped: bool,
    distant: bool,
    depth_change: bool,
    lifted: bool,
}
impl Arc {
    // Keep the full trajectories for touch detection. For energy loss,
    // compare travel over equal durations around the bottom. Interpolate
    // the boundary when the phones deliver frames at uneven intervals.
    fn height(p: Sample, leg: &[Sample], span: f64) -> f64 {
        let mut last = p;
        let mut height = 0.0_f64;
        for &q in leg {
            if (q.t - p.t).abs() > span {
                let f = (span - (last.t - p.t).abs()) / (q.t - last.t).abs();
                height = height.max(p.y - last.y - f * (q.y - last.y));
                break;
            }
            height = height.max(p.y - q.y);
            last = q;
        }
        height / p.r
    }

    fn saved(&self) -> bool {
        !self.depth_change
            && self.span >= 100.
            && self.rise > 3.
            && (self.turned || self.rise > 4.0_f64.max(self.fall * 0.9))
    }

    fn weak(&self) -> bool {
        if self.depth_change || self.turned {
            return false;
        }
        let (fall, rise) = self.matched;
        let short = self.near
            && self.span >= 90.
            && self.fall > 3.5
            && fall > 3.
            && rise < fall * 0.78
            && (self.floor || rise < 3.);
        let loss = if self.near { 0.73 } else { 0.67 };
        let depleted = self.span >= 125.
            && fall > 4.8
            && rise < fall * loss
            && (self.near || fall > 7. || rise < 3.2);
        self.clipped || self.distant || (self.low && (short || depleted))
    }

    fn drained(&self) -> bool {
        let (fall, rise) = self.matched;
        self.low && !self.depth_change && self.span >= 125. && fall > 4.8 && rise < fall * 0.73
    }

    fn landing(arcs: &[Self]) -> bool {
        // Two independent shrinking rebounds can corroborate a glancing
        // bounce even when parallax in a third view looks like a turn.
        let corroborated = arcs.iter().filter(|a| a.weak() || a.drained()).count() >= 2;
        let drop = arcs
            .iter()
            .any(|a| a.weak() || (corroborated && !a.turned && a.drained()));
        let saved = arcs
            .iter()
            .any(|a| a.lifted || (a.saved() && (!corroborated || a.rise > a.fall * 0.9)));
        drop && !saved
    }
}

mod flight;
#[cfg(test)]
mod floor_tests;

impl View {
    // Compare relative brightness within a single exposure. A dark kit
    // and a light kit can have the same normalized RGB, and two phones
    // may use different exposure values. Require both extremes in frame.
    fn light_shirt(&self, contact: Contact, point: Sample) -> Option<bool> {
        if !contact.raised || contact.distance >= 1.65 || (point.t - contact.pose_time).abs() > 110.
        {
            return None;
        }
        let brightness = |rgb: [f64; 3]| rgb.iter().sum::<f64>() / 3.;
        let own = brightness(contact.shirt?);
        let pose = self.poses.iter().find(|p| p.t == contact.pose_time)?;
        // A medium shade can be darker than a white shirt in one view
        // and brighter than a black shirt in another. Leave it unassigned.
        let light = own >= 130.;
        if !light && own > 75. {
            return None;
        }
        for teammate in pose.people.iter().filter(|p| p.id != contact.id) {
            let Some(other) = teammate.shirt.map(brightness) else {
                continue;
            };
            if (light && other <= 75. || !light && other >= 130.)
                && own.max(other) > 3. * own.min(other)
            {
                return Some(light);
            }
        }
        None
    }

    fn point(&self, t: f64, limit: f64) -> Option<Sample> {
        self.path
            .iter()
            .filter(|s| (s.t - t).abs() <= limit)
            .min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()))
            .copied()
    }
    fn alternating(&self, t: f64) -> bool {
        let mut distinct: VecDeque<Sample> = VecDeque::new();
        for p in self.path.iter().filter(|p| (p.t - t).abs() <= MERGE) {
            if distinct
                .back()
                .is_some_and(|c| c.distance(*p) < c.r.max(p.r))
            {
                continue;
            }
            if distinct.len() == 3 {
                let [a, b, c] = [distinct[0], distinct[1], distinct[2]];
                let step = a.distance(b).min(b.distance(c)).min(c.distance(*p));
                if p.t - a.t <= 260.
                    && b.t <= t
                    && c.t >= t
                    && step > 3. * a.r.max(b.r).max(c.r).max(p.r)
                    && a.distance(c).max(b.distance(*p)) < step * 0.5
                {
                    return true;
                }
                distinct.pop_front();
            }
            distinct.push_back(*p);
        }
        false
    }

    // One vote per camera. A wrist in front of a passing ball by itself
    // cannot cause a hand call. Estimate ground from the supporting shoe.
    fn contact(&self, p: Sample) -> (Option<Contact>, Option<f64>) {
        let mut best = None;
        let mut cost = f64::INFINITY;
        let mut ground = None;
        let mut ground_cost = f64::INFINITY;
        for pose in &self.poses {
            let dt = (pose.t - p.t).abs();
            if dt > 740. {
                continue;
            }
            for player in &pose.people {
                let pts = &player.landmarks;
                if pts.len() != 33 {
                    continue;
                }
                let hx = (pts[23].x + pts[24].x) * 0.5 * self.aspect;
                let hy = (pts[23].y + pts[24].y) * 0.5;
                let dy = hy - (pts[11].y + pts[12].y) * 0.5;
                let scale = dy.hypot(hx - (pts[11].x + pts[12].x) * 0.5 * self.aspect);
                if scale < 0.035 || dy < 0.2 * scale {
                    continue;
                }
                let support = pts[27..]
                    .iter()
                    .filter(|a| a.visibility > 0.42 && a.y > hy + scale)
                    .max_by(|a, b| a.y.total_cmp(&b.y));
                if let Some(foot) = support {
                    let dx = (p.x - foot.x * self.aspect).abs();
                    let quality = dx / (scale * 2.) + (scale / (p.r * 7.)).ln().abs() + dt / 1600.;
                    if dx < scale * 1.85
                        && scale > p.r * 3.1
                        && scale < p.r * 14.
                        && quality < ground_cost
                    {
                        ground = Some(foot.y - p.r);
                        ground_cost = quality;
                    }
                }
                if dt > 230. || (hx - p.x).abs() > 1.9 * scale + 3. * p.r {
                    continue;
                }
                let ratio = scale / p.r;
                if !(2.5..=17.).contains(&ratio) {
                    continue;
                }
                // A direct strike below the waist needs a comparable depth,
                // two planted legs and a front-facing pelvis.
                if dt < 110.
                    && (5.0..13.0).contains(&ratio)
                    && (p.x - hx).abs() < 0.075 * scale
                    && (p.y - hy) > 0.055 * scale
                    && (p.y - hy) < 0.19 * scale
                    && (pts[23].x - pts[24].x).abs() * self.aspect > 0.21 * scale
                    && pts[23..27].iter().all(|q| q.visibility >= 0.48)
                    && pts[25..27]
                        .iter()
                        .all(|q| q.y > hy + 0.46 * scale && q.z.unwrap_or_default() > -0.23)
                {
                    let d = (p.x - hx).hypot(p.y - hy - 0.12 * scale) / (p.r + 0.06 * scale);
                    if d + dt / 340. < cost {
                        cost = d + dt / 340.;
                        best = Some(Contact {
                            id: player.id,
                            x: hx,
                            scale,
                            part: "groin",
                            distance: d,
                            raised: false,
                            pose_time: pose.t,
                            raised_palm: false,
                            shirt: player.shirt,
                        });
                    }
                }
                for (i, q) in pts.iter().enumerate() {
                    if q.visibility < 0.44 {
                        continue;
                    }
                    let (part, reach) = match i {
                        0..=10 => ("face", 0.17),
                        11..=14 => ("body", 0.22),
                        15..=22 => ("hand", 0.12),
                        23 | 24 => ("body", 0.22),
                        25 | 26 => ("knee", 0.15),
                        _ => ("foot", 0.13),
                    };
                    let dx = q.x * self.aspect - p.x;
                    let dy = q.y - p.y;
                    let mut gap = dx.hypot(dy);
                    if matches!(i,13..=16|25..=32) && pts[i - 2].visibility >= 0.48 {
                        let u = (pts[i - 2].x - q.x) * self.aspect;
                        let v = pts[i - 2].y - q.y;
                        let t = (-(u * dx + v * dy) / (u * u + v * v).max(1e-8)).clamp(0., 1.);
                        gap = gap.min((dx + t * u).hypot(dy + t * v));
                    }
                    let d = gap / (p.r + scale * reach);
                    let raised = i >= 25 && support.is_some_and(|f| f.y - q.y > scale * 0.29);
                    let c = d
                        + dt / 340.
                        + (1. - q.visibility) * 0.5
                        + 0.55 * (ratio / 7.).ln().abs()
                        + if part == "hand" {
                            0.3
                        } else if raised {
                            -0.24
                        } else {
                            0.
                        };
                    if c < cost && d < 2.6 {
                        cost = c;
                        best = Some(Contact {
                            id: player.id,
                            x: hx,
                            scale,
                            part,
                            distance: d,
                            raised,
                            pose_time: pose.t,
                            // The segment from elbow to wrist is useful for
                            // tracking a player but cannot prove a hand foul.
                            raised_palm: part == "hand"
                                && q.visibility >= 0.65
                                && dx.hypot(dy) < 0.55 * (p.r + scale * reach)
                                && p.y < hy - 0.22 * scale
                                && (3.8..13.).contains(&ratio),
                            shirt: player.shirt,
                        });
                    }
                }
                if cost > 2.65
                    && (p.x - hx).abs() < scale * 1.2
                    && (p.y - hy).abs() < scale * 1.9
                    && dt < 170.
                {
                    cost = 2.65;
                    best = Some(Contact {
                        id: player.id,
                        x: hx,
                        scale,
                        part: "player",
                        distance: 2.6,
                        raised: false,
                        pose_time: pose.t,
                        raised_palm: false,
                        shirt: player.shirt,
                    });
                }
            }
        }
        (best, ground)
    }

    fn arc(&self, p: Sample, level: Option<f64>) -> Arc {
        let mut sides = [Vec::new(), Vec::new()];
        let mut steps = 0;
        let (mut smallest, mut largest) = (p.r, p.r);
        for (i, side) in sides.iter_mut().enumerate() {
            let mut last = p;
            let it: Box<dyn Iterator<Item = &Sample> + '_> = if i == 0 {
                Box::new(self.path.iter().rev().filter(|q| q.t < p.t))
            } else {
                Box::new(self.path.iter().filter(|q| q.t > p.t))
            };
            for q in it {
                let dt = (q.t - p.t).abs();
                if dt > 355. || !last.connects(*q) {
                    break;
                }
                if last.distance(*q) > 0.8 * last.r.max(q.r) {
                    steps += 1;
                }
                smallest = smallest.min(q.r);
                largest = largest.max(q.r);
                side.push(*q);
                last = *q;
            }
        }
        let [before, after] = sides;
        let first = before.last().copied().unwrap_or(p);
        let last = after.last().copied().unwrap_or(p);
        let span = if before.len() >= 2 && after.len() >= 2 {
            (p.t - first.t).min(last.t - p.t).min(300.)
        } else {
            0.
        };
        let dx = (first.x - p.x) / p.r;
        let ex = (last.x - p.x) / p.r;
        let fall = Arc::height(p, &before, 355.);
        let rise = Arc::height(p, &after, 355.);
        let near = level.is_some_and(|l| (p.y - l).abs() < 2.1 * p.r);
        // A slow camera may hold the bottom for more than one exposure.
        // Include the descent into the first copy of that bottom.
        let held = before
            .iter()
            .take_while(|q| {
                near && p.t - q.t < 230.
                    && (p.x - q.x).abs() < 1.5 * p.r
                    && (p.y - q.y).abs() < 0.6 * p.r
            })
            .last()
            .map_or(0., |q| p.t - q.t);
        let matched = (
            Arc::height(p, &before, span + if held >= 90. { held } else { 0. }),
            Arc::height(p, &after, span),
        );
        // A foreground shoe is a poor floor reference for a distant ball.
        // Require a long, sharply depleted flight or a near-vertical drop.
        let distant = p.y > 0.62
            && span >= 220.
            && ((fall > 12.
                && rise < fall * 0.6
                && level.is_some_and(|l| (l - p.y).abs() < 6. * p.r))
                || (fall > 8.
                    && rise < 3.
                    && rise < fall * 0.4
                    && dx.abs() < 1.5
                    && ex.abs() < 3.));
        // A side exit can truncate a rebound. Only use it when the ball
        // was already low and visibly travelling out of the picture.
        let clipped = p.y > 0.69
            && span >= 75.
            && fall > 7.
            && rise < 3.
            && rise < fall * 0.4
            && ((last.x < last.r && ex < 0.) || (last.x + last.r > self.aspect && ex > 0.));
        Arc {
            fall,
            rise,
            steps,
            span,
            matched,
            clipped,
            distant,
            lifted: false,
            // A doubling in apparent radius makes vertical image travel
            // unreliable as a comparison of the two heights.
            depth_change: largest > smallest * 2.,
            turned: dx * ex > 0. && dx.abs().min(ex.abs()) > 0.85 && (dx + ex).abs() > 2.35,
            low: p.y > 0.69 || level.map_or(p.y > 0.59, |l| p.y > l - 2. * p.r),
            near,
            floor: near && level.is_some_and(|l| p.y >= l - 0.84 * p.r),
        }
    }

    // Trace the descent into a stationary patch backwards without crossing
    // a cut or a long gap in the camera signal.
    fn descended_to(&self, p: Sample) -> bool {
        let mut last = p;
        let mut steps = 0;
        for &q in self.path.iter().rev().filter(|q| q.t < p.t) {
            if p.t - q.t > 400. || !last.connects(q) {
                break;
            }
            if last.y - q.y > 0.4 * p.r {
                steps += 1;
            }
            if steps >= 2 && p.y - q.y > 2.5 * p.r {
                return true;
            }
            last = q;
        }
        false
    }

    // A drop can flatten into a roll without ever producing a reversal.
    // Require a continuous descent and a stretch of horizontal travel
    // near the support height, with little change in size.
    fn rollout(&self, now: f64) -> Option<f64> {
        let p = *self.path.back()?;
        if now - p.t > 150. || p.y < 0.6 {
            return None;
        }
        let mut first = p;
        let mut count = 1;
        for &q in self.path.iter().rev().skip(1) {
            if p.t - q.t > 350. || !first.connects(q) || (p.y - q.y).abs() > 0.85 * p.r {
                break;
            }
            first = q;
            count += 1;
        }
        if count < 4
            || p.t - first.t < 205.
            || (p.x - first.x).abs() < 2.5 * p.r
            || !self.descended_to(first)
        {
            return None;
        }
        let (_, level) = self.contact(first);
        level
            .map_or(first.y >= 0.69, |l| first.y >= l - 2. * first.r)
            .then_some(first.t)
    }

    // Trace an observed stop back to the end of the descent. A single
    // reappearance after occlusion is not evidence that the ball stayed put.
    fn settled(&self, now: f64) -> Option<&'static str> {
        let p = *self.path.back()?;
        if now - p.t > 180. {
            return None;
        }
        let mut start = p;
        let mut count = 1;
        for &q in self.path.iter().rev().skip(1) {
            if p.t - q.t > 900. || !start.connects(q) || p.distance(q) > 1.35 * p.r {
                break;
            }
            count += 1;
            start = q;
        }
        if count < 4 || p.t - start.t < 330. || !self.descended_to(start) {
            return None;
        }
        let (contact, level) = self.contact(p);
        if level.is_some_and(|l| (p.y - l).abs() < 1.7 * p.r) {
            return Some("floor");
        }
        if let Some(c) = contact
            && c.part == "hand"
            && c.distance < 1.
            && self.contact(start).0.is_some_and(|d| {
                d.part == "hand"
                    && d.id == c.id
                    && d.distance < 1.1
                    && c.pose_time - d.pose_time >= 140.
            })
        {
            return Some("hand");
        }
        // Without shoe landmarks require a longer, low stop away from
        // other body parts. A stationary blue object alone never qualifies.
        (level.is_none()
            && p.y >= 0.69
            && p.t - start.t >= 500.
            && contact.is_none_or(|c| c.distance > 1.))
        .then_some("floor")
    }

    // Require vertical travel over several connected samples. Alternating
    // detections of two blue objects travel far but make little progress.
    fn flying(&self, since: f64) -> bool {
        let Some(&p) = self.path.back() else {
            return false;
        };
        let mut last = p;
        let mut steps = 0;
        let mut distance = 0.;
        for &q in self.path.iter().rev().skip(1) {
            if q.t < since || p.t - q.t > 280. || !last.connects(q) {
                break;
            }
            let step = last.distance(q);
            distance += step;
            if step > last.r.max(q.r) * 0.45 {
                steps += 1;
            }
            let radius = p.r.max(q.r);
            if steps >= 2
                && (p.y - q.y).abs() > 2.5 * radius
                && p.distance(q) > (3.5 * radius).max(0.6 * distance)
            {
                return true;
            }
            last = q;
        }
        false
    }
    // The device normally reports the reversal. When part of its sequence
    // was lost, verify both legs of a turn on the receiver. Repeated copies
    // of the lowest frame are a single contact.
    fn reversal(&self, now: Sample) -> Option<f64> {
        let n = self.path.len();
        if n < 4 {
            return None;
        }
        for i in (2..n - 1).rev() {
            let bottom = self.path[i];
            let lag = now.t - bottom.t;
            if lag > 260. || bottom.t < self.track_start {
                break;
            }
            if lag < 50. || bottom.y - now.y < 1.35 * bottom.r || self.path[i + 1].y >= bottom.y {
                continue;
            }
            let mut first = i;
            while first > 1
                && bottom.t - self.path[first - 1].t < 245.
                && (bottom.y - self.path[first - 1].y).abs() < 0.16 * bottom.r
                && (bottom.x - self.path[first - 1].x).abs() < bottom.r
            {
                first -= 1;
            }
            let arrival = self.path[first];
            let prev = self.path[first - 1];
            if arrival.y <= prev.y || !arrival.connects(prev) || prev.t < self.track_start {
                continue;
            }
            let Some(approach) = self.point(arrival.t - 160., 100.) else {
                continue;
            };
            if approach.t < self.track_start {
                continue;
            }
            let fall = (bottom.y - approach.y) / bottom.r;
            let rise = (bottom.y - now.y) / bottom.r;
            if (first < i && (fall < 2. || rise < 2.))
                || (fall < 1.28 && (fall < 0.6 || rise < 2.5 || lag > 205.))
            {
                continue;
            }
            if (i + 1..n).all(|j| {
                self.path[j].connects(self.path[j - 1])
                    && self.path[j].y <= self.path[j - 1].y + 0.5 * bottom.r
            }) {
                return Some(bottom.t);
            }
        }
        None
    }

    fn observe(&mut self, t: f64, b: &Ball) -> (bool, Option<f64>) {
        let p = Sample {
            t,
            x: b.x * self.aspect,
            y: b.y,
            r: b.r * self.aspect,
            confidence: b.confidence,
        };
        let prev = self.path.back().copied();
        if let Some(last) = prev
            && t - last.t <= 210.
            && p.distance(last) > p.r.max(last.r) * (5. + 0.18 * (t - last.t))
        {
            // A jump starts a new track. Retain the old samples until
            // pending turns have been judged with the delayed poses.
            self.track_start = t;
        }
        self.path.push_back(p);
        while self.path.len() > 180 || self.path[0].t < t - 1700. {
            self.path.pop_front();
        }
        let moving = self.flying(t - 280.);
        // Recover a clipped reversal if several positions support both legs.
        // Do this on the receiver too, since an unreliable stream may skip a sample.
        let mut hit = if b.hit {
            b.hit_time.or_else(|| {
                self.path
                    .iter()
                    .rev()
                    .take_while(|q| q.t > t - 275. && q.t >= self.track_start)
                    .max_by(|a, b| a.y.total_cmp(&b.y))
                    .map(|q| q.t)
            })
        } else {
            None
        };
        if hit.is_none() {
            hit = self.reversal(p);
        }
        if hit.is_none() {
            hit = self.recovered_turn(p);
        }
        hit = hit.filter(|h| {
            *h <= t
                && *h >= t - 350.
                && *h >= self.path[0].t - 1.
                && *h >= self.track_start - 1.
                && self.last_report.is_none_or(|last| *h > last + MERGE)
        });
        if hit.is_some() {
            self.last_report = hit;
        }
        (moving, hit)
    }
}

struct Pending {
    time: f64,
    votes: BTreeMap<u32, f64>,
    upper: bool,
}
#[derive(Default)]
pub struct Game {
    pub learning: crate::learning::Learning,
    pub score: u32,
    pub history: Vec<u32>,
    pub teachable: Option<crate::quick::Round>,
    alternatives: [u32; crate::quick::VARIANTS.len()],
    manual: bool,
    pub team: bool,
    pub paused: bool,
    pub can_undo: bool,
    views: BTreeMap<u32, View>,
    pending: Vec<Pending>,
    last: BTreeMap<u32, Contact>,
    locations: BTreeMap<u32, Sample>,
    reports: BTreeMap<u32, f64>,
    last_time: Option<f64>,
    motion: Option<f64>,
    earliest: f64,
    latest_frame: Option<f64>,
    last_ceiling: Option<f64>,
    pub calls: Vec<Call>,
}

impl Game {
    pub fn switch_team(&mut self, team: bool) {
        self.manual |= self.team != team && self.score != 0;
        self.team = team;
    }

    pub fn remove(&mut self, id: u32) {
        self.views.remove(&id);
        self.last.remove(&id);
        self.locations.remove(&id);
        self.reports.remove(&id);
        for p in &mut self.pending {
            p.votes.remove(&id);
        }
        self.pending.retain(|p| !p.votes.is_empty());
    }
    fn call(
        &mut self,
        t: f64,
        kind: &'static str,
        reason: &'static str,
        views: usize,
        effect: Option<&'static str>,
    ) {
        self.calls.push(Call {
            time: t,
            kind,
            evidence: reason,
            views,
            score: self.score,
            effect,
        });
    }
    pub fn reset(&mut self, t: f64, reason: &'static str, views: usize) {
        if self.score > 0 {
            self.teachable = (self.team && !self.manual && self.learning.active_id().is_none())
                .then_some(crate::quick::Round {
                    id: t.round() as u64,
                    score: self.score,
                    alternatives: self.alternatives,
                });
            self.history.push(self.score);
            self.can_undo = true;
        }
        self.alternatives.fill(0);
        self.manual = false;
        self.call(
            t,
            reason,
            match reason {
                "floor" => "Low rebound or settled ball",
                "hand" => "Hand contact",
                "lost" => "No motion for three seconds",
                _ => "Manual reset",
            },
            views,
            None,
        );
        self.score = 0;
        self.clear(t + if reason == "floor" { 950. } else { 200. });
    }
    fn clear(&mut self, at: f64) {
        self.earliest = at;
        self.motion = None;
        self.last_time = None;
        self.latest_frame = None;
        self.last_ceiling = None;
        self.last.clear();
        self.locations.clear();
        self.reports.clear();
        self.pending.clear();
        self.views.clear();
    }
    pub fn undo(&mut self, t: f64) {
        if self.can_undo && self.score == 0 {
            self.teachable = None;
            self.manual = true;
            self.can_undo = false;
            self.clear(t);
            self.score = self.history.pop().unwrap_or_default();
            self.call(t, "undo", "Restored previous round", 0, None);
        }
    }
    pub fn pause(&mut self, t: f64) {
        self.paused = !self.paused;
        self.clear(t);
        self.call(
            t,
            if self.paused { "pause" } else { "resume" },
            "Manual",
            0,
            None,
        );
    }
    pub fn adjust(&mut self, t: f64, amount: i32) {
        let opening = self.score == 0;
        self.score = self.score.saturating_add_signed(amount);
        self.manual = self.score != 0;
        if self.score == 0 {
            self.alternatives.fill(0);
        }
        if opening && self.score > 0 && !self.paused {
            // A manually entered first point starts the same loss clock.
            // Anchor it here even if the first camera connects much later.
            self.motion = Some(t);
            self.latest_frame = Some(t);
        }
        self.can_undo = false;
        self.call(t, "correction", "Manual adjustment", 0, None);
    }

    pub fn input(&mut self, id: u32, obs: &Observation) {
        if self.paused {
            return;
        }
        let (stamp, ball) = match obs {
            Observation::Frame { stamp, result, .. } => (stamp, result.as_ref()),
            Observation::Pose { stamp, .. } => (stamp, None),
            _ => return,
        };
        let t = stamp.captured_at;
        if t < self.earliest {
            return;
        }
        let geometry = (stamp.width, stamp.height, stamp.epoch);
        if let Some(v) = self.views.get(&id)
            && v.geometry != geometry
        {
            if stamp.epoch < v.geometry.2 {
                return;
            }
            self.remove(id);
        }
        let active = self.active_time();
        let view = self.views.entry(id).or_insert_with(|| View {
            geometry,
            aspect: stamp.width as f64 / stamp.height.max(1) as f64,
            ..View::default()
        });
        if let Observation::Pose { players, .. } = obs {
            if view.poses.back().is_none_or(|p| p.t < t) {
                view.poses.push_back(Pose {
                    t,
                    people: players.clone(),
                });
                while view.poses.len() > 45 || view.poses[0].t < t - 1700. {
                    view.poses.pop_front();
                }
            }
            return;
        }
        if t <= view.frame {
            return;
        }
        view.frame = t;
        // Freeze the loss timer over camera outages, including a laptop
        // sleep where the receiver itself had no ticks during the gap.
        if let Some(last) = self.latest_frame
            && t - last >= 500.
        {
            self.motion = active.map(|active| active + t - last);
        }
        self.latest_frame = Some(t.max(self.latest_frame.unwrap_or(t)));
        let Some(b) = ball.filter(|b| b.r > 0.001 && b.confidence >= 0.42) else {
            return;
        };
        let (moving, hit) = view.observe(t, b);
        if moving {
            self.motion = Some(t.max(self.motion.unwrap_or(0.)));
        }
        let upper = hit.is_none();
        let Some(time) = hit.or_else(|| view.upper_turn()) else {
            return;
        };
        if time < self.earliest || self.last_time.is_some_and(|last| time <= last + MERGE) {
            return;
        }
        if let Some(group) = self
            .pending
            .iter_mut()
            .find(|p| p.upper == upper && (p.time - time).abs() <= MERGE)
        {
            group.votes.entry(id).or_insert(time);
        } else {
            self.pending.push(Pending {
                time,
                votes: BTreeMap::from([(id, time)]),
                upper,
            });
            self.pending.sort_by(|a, b| a.time.total_cmp(&b.time));
        }
    }

    // Wait for the same delayed poses as a kick. A deflection at a raised
    // palm is a hand call even if the ball reaches the top of the image.
    fn decide_upper(&mut self, group: Pending) {
        let t = group.time;
        if self
            .pending
            .iter()
            .any(|g| !g.upper && (g.time - t).abs() <= MERGE)
        {
            return;
        }
        let mut high = false;
        let mut hand = false;
        let mut nearby = false;
        for (&id, view) in &self.views {
            let vote = group.votes.get(&id).copied();
            let Some(p) = view.point(vote.unwrap_or(t), 75.) else {
                continue;
            };
            high |= vote.is_some() && view.above_head(p);
            if let Some(c) = view.contact(p).0
                && c.distance < 1.1
            {
                if c.part != "hand" {
                    return;
                }
                nearby = true;
                hand |= vote.is_some() && c.palm_at(p);
            }
        }
        if hand {
            self.reset(t, "hand", group.votes.len());
        } else if high && !nearby && self.last_ceiling.is_none_or(|last| t > last + 550.) {
            self.last_ceiling = Some(t);
            self.call(
                t,
                "ceiling",
                "Abrupt overhead reversal",
                group.votes.len(),
                None,
            );
        }
    }

    fn decide(&mut self, group: Pending, now: f64) {
        let t = group.time;
        let n = group.votes.len();
        if self.last_time.is_some_and(|last| t <= last + MERGE) {
            return;
        }
        if group.upper {
            self.decide_upper(group);
            return;
        }
        let mut contacts = BTreeMap::new();
        let mut points = BTreeMap::new();
        let mut arcs = vec![];
        for (&id, view) in &self.views {
            let moment = group.votes.get(&id).copied().unwrap_or(t);
            let Some(p) = view.point(moment, 85.) else {
                continue;
            };
            if view.alternating(moment) {
                continue;
            }
            let (contact, level) = view.contact(p);
            let mut arc = view.arc(p, level);
            // A projected ankle can overlap a ball on the floor. A save
            // needs both a raised leg and space below the ball in this view.
            arc.lifted = contact.is_some_and(|c| c.raised && c.distance < 1.)
                && arc.rise > 1.8
                && level.is_some_and(|l| l - p.y > 2. * p.r);
            if arc.steps >= 2 || arc.steps > 0 && contact.is_some_and(|c| c.distance < 1.1) {
                points.insert(id, p);
                if let Some(c) = contact {
                    contacts.insert(id, c);
                }
            }
            if group.votes.contains_key(&id) {
                arcs.push(arc);
            }
        }
        let best = contacts
            .values()
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
            .copied();
        let kick = contacts.values().any(|c| c.raised && c.distance < 1.28);
        if n == 1
            && !kick
            && best.is_none_or(|c| c.distance > 1.1)
            && self
                .views
                .iter()
                .any(|(id, view)| !group.votes.contains_key(id) && view.passing_over(t))
        {
            self.call(t, "ignored", "Uninterrupted pass in another view", n, None);
            return;
        }
        if Arc::landing(&arcs) {
            self.reset(t, "floor", n);
            return;
        }
        let header = contacts.iter().find_map(|(id, &c)| {
            (group.votes.contains_key(id) && self.views[id].short_header(points[id], c))
                .then_some(*id)
        });
        let reliable = header.is_some()
            || arcs.iter().any(|a| {
                a.steps >= 3 && a.fall > 1. && a.rise > 1. && (a.fall > 2.5 || a.rise > 2.5)
            })
            || group
                .votes
                .iter()
                .any(|(id, &at)| self.views[id].confirms_turn(at));
        let unsupported_opening =
            self.score == 0 && self.team && n == 1 && contacts.is_empty() && points.len() < 2;
        if arcs.is_empty()
            || (!reliable && !(arcs.len() > 1 || kick))
            || unsupported_opening
            || (self.score == 0
                && !arcs
                    .iter()
                    .any(|a| a.steps >= 3 && a.fall > 1.5 && a.rise > 1.5))
        {
            self.call(t, "ignored", "Insufficient continuous motion", n, None);
            return;
        }
        let overlap = self.reports.values().any(|&old| t - old < MERGE);
        let distinct = group
            .votes
            .iter()
            .any(|(id, &now)| self.reports.get(id).is_some_and(|old| now - old >= MERGE));
        if !distinct
            && (overlap
                || self.last_time.is_some_and(|last| t - last < 325.) && arcs.len() == 1 && !kick)
        {
            self.call(t, "ignored", "Possible duplicate across cameras", n, None);
            return;
        }
        // A passing ball often overlaps a bystander's wrist. A foul needs
        // an observed deflection at a raised palm and no competing contact.
        if reliable
            && !kick
            && contacts
                .iter()
                .any(|(id, c)| group.votes.contains_key(id) && c.palm_at(points[id]))
            && !contacts
                .values()
                .any(|c| c.part != "hand" && c.distance <= 1.)
        {
            self.reset(t, "hand", n);
            return;
        }
        // A supporting view can lose the ball to a player a few frames
        // before impact. Its last measured position may help identify
        // the receiver, but must never trigger or veto a touch or drop.
        if self.team && n == 1 && self.score > 0 {
            for (&id, view) in &self.views {
                if group.votes.contains_key(&id) || points.contains_key(&id) {
                    continue;
                }
                let Some(p) = view.point(t, 165.) else {
                    continue;
                };
                if (p.t - t).abs() <= 85. || view.alternating(t) {
                    continue;
                }
                let (Some(c), level) = view.contact(p) else {
                    continue;
                };
                if c.part != "hand" && c.distance < 1.65 && view.arc(p, level).steps >= 2 {
                    points.insert(id, p);
                    contacts.insert(id, c);
                }
            }
        }
        let witnessed_both = |id: &u32| {
            group.votes.contains_key(id)
                && self.reports.get(id).is_some_and(|old| {
                    self.locations
                        .get(id)
                        .is_some_and(|p| (p.t - old).abs() <= 85.)
                })
        };
        let mut same = 0.;
        let mut changed = 0.;
        let mut clear_repeat = false;
        let mut wide = 0;
        let mut longest = 0.0_f64;
        let mut tracked_passes = 0;
        let mut pass_width = 0.0_f64;
        let mut stable_views = 0;
        let mut depth_change = false;
        let mut beyond_reach = false;
        let mut passed_in_depth = false;
        for (id, p) in &points {
            let Some(q) = self.locations.get(id) else {
                continue;
            };
            if !(350.0..=2100.).contains(&(p.t - q.t)) {
                continue;
            }
            if n >= 2
                && self.reports.len() >= 2
                && witnessed_both(id)
                && contacts
                    .get(id)
                    .into_iter()
                    .chain(self.last.get(id))
                    .any(|c| c.distance < 1.1 && c.part != "hand")
                && self.views[id].depth_pass(*q, *p)
            {
                passed_in_depth = true;
            }
            let r = p.r.max(q.r);
            let separation = (p.x - q.x).abs() / r;
            longest = longest.max(separation);
            let ratio = p.r.min(q.r) / r;
            if self.team && n >= 2 && reliable {
                let width = self.views[id].pass_width(*q, *p);
                if width > 0. {
                    tracked_passes += 1;
                    pass_width = pass_width.max(width);
                }
                if witnessed_both(id) && ratio > 0.6 && (450.0..=1450.).contains(&(p.t - q.t)) {
                    stable_views += 1;
                }
            }
            if separation > 8. {
                wide += 1;
                beyond_reach |= contacts
                    .get(id)
                    .is_some_and(|c| (c.x - q.x).abs() > 1.55 * c.scale)
                    || self
                        .last
                        .get(id)
                        .is_some_and(|c| (c.x - p.x).abs() > 1.55 * c.scale);
            }
            if ratio < 0.56 && (contacts.contains_key(id) || self.last.contains_key(id)) {
                depth_change = true;
            }
        }
        for (id, c) in &contacts {
            if let Some(old) = self.last.get(id)
                && self.locations.get(id).is_some_and(|p| t - p.t < LOST)
            {
                let direct = c.distance < 1.35 && old.distance < 1.65;
                // A camera seeing both reversals outweighs a projection
                // through a bystander. A raised shoe on each reversal
                // breaks a tie with an overlapping torso.
                let weight = if !direct || !witnessed_both(id) {
                    1.
                } else if c.part == "foot" && c.raised && old.part == "foot" && old.raised {
                    2.5
                } else {
                    2.
                };
                let dx = (old.x - c.x).abs() / old.scale.max(c.scale);
                let visible_together = self.views[id].poses.iter().any(|pose| {
                    pose.people.iter().any(|p| p.id == old.id)
                        && pose.people.iter().any(|p| p.id == c.id)
                });
                // After a longer occlusion, IDs alone can be stale.
                // Require a close contact and a recent pose of both players.
                if t - self.locations[id].t >= 2300. && (!visible_together || c.distance > 1.1) {
                    continue;
                }
                let distinct_size = old.scale.min(c.scale) < 0.7 * old.scale.max(c.scale);
                let different_shirt = c.shirt_distance(*old).is_some_and(|d| d > 0.16);
                if old.id != c.id
                    && (visible_together || dx > 0.82 || distinct_size || different_shirt)
                {
                    changed += weight;
                } else if header == Some(*id)
                    && old.id == c.id
                    && old.distance > 1.
                    && !self.reports.contains_key(id)
                    && self.locations.iter().any(|(side, &from)| {
                        side != id && self.views[side].crossed_to_receiver(from, t)
                    })
                {
                    // This camera didn't witness the previous kick and
                    // only projected it near the foreground player.
                    changed += 1.;
                } else if old.id == c.id || dx < 0.52 {
                    if direct && old.id == c.id {
                        clear_repeat = true;
                    }
                    same += weight;
                }
            }
        }
        // Two independent projections or a measured player out of reach
        // can resolve a pass through a partial occlusion. A clear repeat
        // takes precedence over displacement alone.
        if !clear_repeat
            && (wide >= 2
                || wide > 0 && depth_change
                || beyond_reach
                || passed_in_depth
                || longest > 14.
                    && reliable
                    && (n > 1 || !self.last.is_empty() || !contacts.is_empty()))
        {
            changed += 1.25;
        }
        if same == 0. && changed == 0. && self.last_time.is_some_and(|time| t - time > 400.) {
            // Avoid comparing bystander clothing across disjoint views.
            let shirts = contacts
                .values()
                .filter(|c| c.distance < 1.35)
                .flat_map(|c| {
                    self.last
                        .values()
                        .filter(|old| old.distance < 1.65)
                        .filter_map(|old| c.shirt_distance(*old))
                });
            if shirts.reduce(f64::min).is_some_and(|d| d > 0.16) {
                changed += 1.;
            }
            // If each end is visible to a different camera, two raised
            // legs with opposing shirt contrast can identify the pass.
            if changed == 0.
                && reliable
                && contacts.len() == 1
                && self.last.len() == 1
                && let Some((&id, &c)) = contacts.first_key_value()
                && let Some((&prev, &old)) = self.last.first_key_value()
                && id != prev
                && group.votes.contains_key(&id)
                && self.reports.contains_key(&prev)
                && c.distance.min(old.distance) < 1.
                && (400.0..=1500.).contains(&(points[&id].t - self.locations[&prev].t))
                && let Some(light) = self.views[&id].light_shirt(c, points[&id])
                && self.views[&prev].light_shirt(old, self.locations[&prev]) == Some(!light)
            {
                changed += 1.;
            }
        }
        // A foreground player can overlap both ends of a pass. Overrule
        // that projection only with measured travel and corroboration.
        // Two direct same-player votes (weight 4) require a second angle
        // showing the pass, even if three cameras saw the new contact.
        let measured = |width: f64| {
            pass_width >= width
                && (tracked_passes >= 2
                    || (same < 4. && (n >= 3 || changed >= 1.))
                    || (pass_width >= 14. && wide >= 2))
        };
        let measured_pass = measured(9.);
        // Conversely, a single weak change of player ID is inconclusive
        // if at least three cameras saw both turns in the same small area.
        let compact = stable_views >= 3 && longest < 4. && same == 0. && changed == 1.;
        let eligible = self.team && self.score > 0 && self.last_time.is_some();
        // Compare four ways of judging these same candidate passes. Keep
        // only totals in memory. A user's answer never changes live calls.
        if self.team && !self.manual {
            for (counter, (margin, width)) in
                self.alternatives.iter_mut().zip(crate::quick::VARIANTS)
            {
                if !eligible || (!compact && (changed > same + margin || measured(width))) {
                    *counter += 1;
                }
            }
        }
        let mut unresolved = eligible && (compact || (changed <= same && !measured_pass));
        let mut personalized = false;
        if eligible && self.learning.enabled() {
            let started = std::time::Instant::now();
            let flag = |x: bool| f64::from(u8::from(x));
            let mut x = [0.; crate::learning::N];
            // Only observations already consumed at the live decision boundary.
            x[..24].copy_from_slice(&[
                n as f64,
                same,
                changed,
                flag(clear_repeat),
                pass_width,
                tracked_passes as f64,
                stable_views as f64,
                longest,
                wide as f64,
                flag(beyond_reach),
                flag(passed_in_depth),
                flag(reliable),
                flag(compact),
                flag(kick),
                flag(header.is_some()),
                best.map_or(0., |c| c.distance),
                flag(best.is_none()),
                best.map_or(0., |c| (c.pose_time - t).abs()),
                t - self.last_time.unwrap_or(t),
                arcs.iter().map(|a| a.fall).fold(0., f64::max),
                arcs.iter().map(|a| a.rise).fold(0., f64::max),
                arcs.iter().map(|a| a.steps).max().unwrap_or(0) as f64,
                flag(measured_pass),
                flag(best.is_some_and(|c| c.part == "hand")),
            ]);
            // Short measured trajectory, in ball radii. No replay interpolation.
            for (pair, offset) in x[24..]
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip([-180., -90., 90., 180.])
            {
                let mut count = 0.;
                for id in group.votes.keys() {
                    if let Some(p) = points.get(id)
                        && let Some(q) = self.views[id].point(p.t + offset, 55.)
                        && p.r > 0.
                    {
                        pair[0] += (q.x - p.x).abs() / p.r;
                        pair[1] += (q.y - p.y) / p.r;
                        count += 1.;
                    }
                }
                if count > 0. {
                    pair[0] /= count;
                    pair[1] /= count;
                }
            }
            let fresh = self
                .views
                .values()
                .filter(|v| v.frame > 0. && (-180.0..=500.).contains(&(now - v.frame)))
                .count();
            let count = self.learning.count(t, fresh, !unresolved, x, started);
            personalized = count == unresolved;
            unresolved = !count;
        }
        if unresolved {
            if personalized {
                self.call(t, "unknown", "Personal model withheld pass", n, None);
            } else if compact {
                self.call(t, "repeat", "Same position across cameras", n, None);
            } else if same > 0. {
                self.call(t, "repeat", "Same player", n, None);
            } else {
                self.call(t, "unknown", "Player change unclear", n, None);
            }
        } else {
            self.score += 1;
            self.can_undo = false;
            let effect = contacts
                .iter()
                .filter(|(id, _)| group.votes.contains_key(id))
                .find(|(id, c)| {
                    c.distance < 0.72
                        && matches!(c.part, "face" | "groin")
                        && (c.pose_time - points[id].t).abs() <= 110.
                        && !(c.part == "groin" && kick)
                        && !contacts
                            .values()
                            .any(|other| other.part != c.part && other.distance <= 1.)
                })
                .map(|(_, c)| c.part);
            self.call(
                t,
                "count",
                if personalized {
                    "Personal model confirmed pass"
                } else if measured_pass && changed <= same {
                    "Pass confirmed by ball flight"
                } else {
                    best.map_or("Reversal", |c| {
                        if c.part == "hand" {
                            "Player near wrist"
                        } else {
                            c.part
                        }
                    })
                },
                n,
                effect,
            );
        }
        self.last_time = Some(t);
        // Never get stuck comparing all later touches to a player who
        // disappeared. An unscored receiver can seed the next comparison.
        if !unresolved
            || same > 0.
            || self.last.is_empty()
            || reliable
                && arcs
                    .iter()
                    .any(|a| a.fall > 3. && a.rise > 3. && !a.depth_change)
            || self.locations.values().all(|p| t - p.t > 1800.)
            || contacts
                .values()
                .any(|c| c.distance < 1.15 && c.part != "hand")
        {
            self.last = contacts;
            self.locations = points;
        }
        self.reports = group.votes;
    }

    fn active_time(&self) -> Option<f64> {
        // An unscored repeat still demonstrates that the rally is live.
        self.motion
            .into_iter()
            .chain(self.last_time)
            .reduce(f64::max)
    }

    fn fresh_frame(&self, now: f64) -> Option<f64> {
        self.views
            .values()
            .map(|v| v.frame)
            .filter(|&t| t > 0. && now - t < 500.)
            .reduce(f64::max)
    }

    pub fn loss_remaining(&self, now: f64) -> Option<f64> {
        if self.score == 0 || self.paused {
            return None;
        }
        let left = LOST - (self.fresh_frame(now)? - self.active_time()?);
        (0.0..=2000.).contains(&left).then_some(left)
    }

    /// Also used by the live receiver to wake at the decision boundary.
    /// Only a recent but lagging pose stream in a voting view can extend it.
    pub fn decision_due(&self) -> Option<f64> {
        let group = self.pending.first()?;
        let wait_for_pose = self.team
            && group.votes.keys().any(|id| {
                self.views
                    .get(id)
                    .and_then(|v| v.poses.back())
                    .is_some_and(|p| (145.0..560.).contains(&(group.time - p.t)))
            });
        Some(group.time + if wait_for_pose { MAX_POSE_WAIT } else { DECIDE })
    }

    pub fn advance(&mut self, now: f64) {
        if self.paused {
            return;
        }
        while self.decision_due().is_some_and(|deadline| now >= deadline) {
            let group = self.pending.remove(0);
            self.decide(group, now);
        }
        if self.score == 0 {
            return;
        }
        let Some(frame) = self.fresh_frame(now) else {
            return;
        };
        let active = self.active_time();
        if let Some(at) = self.views.values().find_map(|v| v.rollout(now))
            && self.last_time.is_none_or(|t| at > t + MERGE)
            && !self.views.values().any(|v| v.flying(at))
        {
            self.reset(at, "floor", 1);
            return;
        }
        if active.is_none_or(|t| frame - t < 330.) {
            return;
        }
        if let Some(reason) = self.views.values().find_map(|v| v.settled(now)) {
            self.reset(frame, reason, 1);
        } else if active.is_some_and(|t| frame - t >= LOST) {
            self.reset(frame, "lost", 0);
        }
    }
}

/// Re-run recorded raw inputs in their original arrival order. Never use
/// saved decisions as inputs, even when they disagree with this build.
pub fn analyze(path: &std::path::Path) -> crate::Result<()> {
    use serde_json::Value;
    use std::io::{BufRead, BufReader};
    let mut game = Game::default();
    let mut cameras = BTreeMap::new();
    let mut start = 0.;
    let mut now = 0.;
    let report = |game: &mut Game, now: f64, start: f64| {
        game.advance(now);
        for c in game.calls.drain(..) {
            println!(
                "{:7.2} {:2} {:8} {} {}",
                (c.time - start) / 1000.,
                c.score,
                c.kind,
                c.views,
                c.evidence
            );
        }
    };
    for line in BufReader::new(std::fs::File::open(path)?).lines() {
        let v: Value = serde_json::from_str(&line?)?;
        let id = v["camera"].as_u64().unwrap_or_default() as u32;
        now = v["at"].as_f64().unwrap_or(now);
        let kind = v["type"].as_str().unwrap_or_default();
        match kind {
            "start" => {
                start = now;
                game.team = v["team"].as_bool().unwrap_or(true);
                game.score = v["score"].as_u64().unwrap_or(0) as u32;
            }
            "camera" => {
                cameras.insert(
                    id,
                    Stamp {
                        width: v["width"].as_u64().unwrap_or(480) as u16,
                        height: v["height"].as_u64().unwrap_or(270) as u16,
                        epoch: v["epoch"].as_u64().unwrap_or(0),
                        captured_at: 0.,
                    },
                );
            }
            "ball" | "pose" => {
                let Some(mut stamp) = cameras.get(&id).cloned() else {
                    continue;
                };
                stamp.captured_at = v["time"].as_f64().unwrap_or(now);
                let obs = if kind == "ball" {
                    Observation::Frame {
                        stamp,
                        result: serde_json::from_value(v["value"].clone())?,
                        stats: None,
                    }
                } else {
                    Observation::Pose {
                        stamp,
                        players: serde_json::from_value(v["value"].clone())?,
                    }
                };
                game.input(id, &obs);
            }
            _ => {}
        }
        report(&mut game, now, start);
    }
    report(&mut game, now + 500., start);
    if game.score > 0 {
        game.history.push(game.score);
    }
    println!("Scores {:?}", game.history);
    Ok(())
}
#[cfg(test)]
mod tests;
