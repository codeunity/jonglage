//! Ordered capture-time samples shared by live view, replay and shadow
//! analysis. No inputs from the renderer, clock, referee or persisted scores.
use super::*;
use crate::calibration::{Ray, V, add, distance, dot, mix, norm, scale, sub};
mod bodies;
mod flight;
pub(super) use bodies::LocalPeople;
mod shadow;
#[cfg(test)]
mod tests;
pub(super) use shadow::Check;
pub(crate) use shadow::report;
pub(super) const ID: u32 = u32::MAX;
pub(super) const DELAY: f64 = 350.;
// Archive reconstruction can wait for both bounding phone poses. Keep the
// lookahead inside the camera history (1.3 s including the ball fit).
pub(super) const ARCHIVE_DELAY: f64 = 850.;
const STEP: f64 = 1000. / 30.;
const MAX_CAMERAS: usize = 4;

// Keep source IDs with the frame. The camera map can change as a phone
// reconnects, and an archive's recording numbers need not be its source IDs.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct Views {
    ids: [u32; MAX_CAMERAS],
    roles: [u8; MAX_CAMERAS],
    // The union of contributing cameras cannot tell us whether two of
    // them saw the same person. Count matches before discarding the groups.
    pub(super) paired: u8,
    pub(super) single: u8,
    // Fresh fits only, indexed by the number of rays accepted per joint.
    pub(super) joints: [u16; 3],
    pub(super) drift: bool,
}
impl Views {
    const ACTIVE: u8 = 1;
    const BALL: u8 = 2;
    const PEOPLE: u8 = 4;
    const DETECTION: u8 = 8;
    const QUARANTINED: u8 = 16;

    fn new(cameras: &BTreeMap<u32, Camera>) -> Self {
        let mut views = Self::default();
        for (slot, &id) in views.ids.iter_mut().zip(cameras.keys()) {
            *slot = id;
        }
        views
    }

    fn mark(&mut self, id: u32, role: u8) {
        self.tag(id, Self::ACTIVE | role);
    }

    fn tag(&mut self, id: u32, role: u8) {
        if let Some(i) = self.ids.iter().position(|&n| n == id) {
            self.roles[i] |= role;
        }
    }

    pub(super) fn detections(self) -> impl Iterator<Item = u32> {
        self.with(Self::DETECTION)
    }

    pub(super) fn quarantined(self) -> impl Iterator<Item = u32> {
        self.with(Self::QUARANTINED)
    }

    fn with(self, role: u8) -> impl Iterator<Item = u32> {
        self.ids
            .into_iter()
            .zip(self.roles)
            .filter_map(move |(id, flags)| (flags & role != 0).then_some(id))
    }

    /// Calibrated feeds with data around this instant, excluding quarantined views.
    pub(super) fn active(self) -> impl Iterator<Item = u32> {
        self.with(Self::ACTIVE)
    }

    /// Inliers for a measured ball, one anchor for a single-camera estimate,
    /// or no current observation for a physics-only prediction or missing ball.
    pub(super) fn ball(self) -> impl Iterator<Item = u32> {
        self.with(Self::BALL)
    }

    /// Views supporting at least one accepted body, excluding held tracks.
    pub(super) fn people(self) -> impl Iterator<Item = u32> {
        self.with(Self::PEOPLE)
    }
}

pub(super) fn clip(label: &str) -> Clip {
    // Floor target is at (0.75, -1.9) on the office plan. Orient the
    // board arrow toward the clock wall. Keep the play centre at z=3.6.
    let (s, c) = (-0.48_f32).sin_cos();
    let room = RoomPose {
        x: 0.1 + 0.75 * c + 5.5 * s,
        z: 5.45 - 5.5 * c + 0.75 * s,
        yaw: -0.48,
        scale: 1.,
    };
    Clip {
        name: format!("{label} · Room"),
        room: Some(room),
        angle_group: Some(0),
        fused: true,
        ..Default::default()
    }
}
fn stage([x, y, z]: V) -> Xyz {
    [x as f32, y as f32, 3.6 - z as f32]
}

#[derive(Default)]
pub(super) struct World {
    cameras: BTreeMap<u32, Camera>,
    next: Option<f64>,
    last: f64,
    flight: flight::Flight,
    shadow: shadow::Referee,
    bodies: bodies::Bodies,
    cut: bool,
    last_cut: Option<f64>,
}
struct Camera {
    rejected: u8,
    suspect: bool,
    lens: Arc<Lens>,
    epoch: u64,
    last: f64,
    offset: f64,
    hits: VecDeque<f64>,
    adjustments: VecDeque<f64>,
    // Include empty frames to distinguish an active camera that cannot see
    // the ball from a stale one. Arrival time would include the display delay.
    frame_times: [f64; 96],
    next_frame: usize,
    balls: VecDeque<flight::Sample>,
    poses: VecDeque<(f64, Vec<Player>)>,
}
impl Camera {
    fn active_at(&self, t: f64) -> bool {
        let query = t - self.offset;
        let near = |u: f64| (-148.0..=34.0).contains(&(u - query));
        !self.suspect
            && (self.frame_times.iter().rev().any(|&u| near(u))
                || self.poses.iter().rev().any(|(u, _)| near(*u)))
    }
}
impl World {
    pub(super) fn push(
        &mut self,
        id: u32,
        obs: &Observation,
        lens: Option<Arc<Lens>>,
        at: f64,
    ) -> bool {
        let (Observation::Frame { stamp, .. } | Observation::Pose { stamp, .. }) = obs else {
            return false;
        };
        let Some(lens) = lens.filter(|l| l.matches(stamp.width.into(), stamp.height.into())) else {
            self.cameras.remove(&id);
            return false;
        };
        let t = stamp.captured_at;
        if !at.is_finite()
            || !t.is_finite()
            || !(-180.0..=2000.).contains(&(at - t))
            || t.abs() > 1e14
        {
            return false;
        }
        self.cameras.retain(|_, c| at - c.last < 3000.);
        if self.cameras.len() >= MAX_CAMERAS && !self.cameras.contains_key(&id) {
            return false;
        }
        if self.cameras.get(&id).is_some_and(|c| c.lens != lens) {
            self.cameras.remove(&id);
            self.cut = true;
        }
        let entry = self.cameras.entry(id).or_insert_with(|| Camera {
            rejected: 0,
            suspect: false,
            lens,
            epoch: stamp.epoch,
            last: t,
            offset: 0.,
            hits: VecDeque::new(),
            adjustments: VecDeque::new(),
            frame_times: [f64::NEG_INFINITY; 96],
            next_frame: 0,
            balls: VecDeque::new(),
            poses: VecDeque::new(),
        });
        if stamp.epoch < entry.epoch {
            return false;
        }
        if entry.epoch != stamp.epoch {
            entry.epoch = stamp.epoch;
            entry.hits.clear();
            // The score reset is a discontinuity for the ball only. People
            // and outfits remain in the room. Keep pre-cut samples until
            // the display has caught up with the referee.
            if self.last_cut.is_none_or(|last| t - last > 180.) {
                self.last_cut = Some(t);
            }
        }
        entry.last = entry.last.max(t);
        match obs {
            Observation::Frame { result, .. } => {
                entry.frame_times[entry.next_frame] = t;
                entry.next_frame = (entry.next_frame + 1) % entry.frame_times.len();
                if let Some(b) = result
                    && let Some(s) = flight::Sample::new(t, b, &entry.lens)
                {
                    entry.balls.push_back(s);
                    if b.hit {
                        self.sync(id, b.hit_time.filter(|u| (u - t).abs() < 220.).unwrap_or(t));
                    }
                }
            }
            Observation::Pose { players, .. } if players.len() <= 6 => {
                entry.poses.push_back((t, players.clone()));
            }
            _ => {}
        }
        let c = self.cameras.get_mut(&id).unwrap();
        while c.balls.len() > 96 || c.balls.front().is_some_and(|s| s.t < at - 1300.) {
            c.balls.pop_front();
        }
        while c.poses.len() > 48 || c.poses.front().is_some_and(|(t, _)| *t < at - 1400.) {
            c.poses.pop_front();
        }
        self.last = self.last.max(t);
        if self.next.is_none_or(|v| t - v > 1200.) {
            self.next = Some(t);
            self.cut = true;
        }
        true
    }
    // A hit is an independent shared timing landmark. Require several
    // consistent pairs before applying a small bounded visual correction.
    fn sync(&mut self, id: u32, t: f64) {
        let Some(&reference) = self.cameras.keys().next() else {
            return;
        };
        let mut matches = vec![];
        for (&other, c) in &self.cameras {
            if other == id || (id != reference && other != reference) {
                continue;
            }
            if let Some(&u) = c.hits.back().filter(|&&u| (u - t).abs() < 65.) {
                matches.push(if id == reference {
                    (other, t - u)
                } else {
                    (id, u - t)
                });
            }
        }
        for (i, d) in matches {
            let c = self.cameras.get_mut(&i).unwrap();
            c.adjustments.push_back(d);
            if c.adjustments.len() > 9 {
                c.adjustments.pop_front();
            }
            if c.adjustments.len() >= 4 {
                let mut v: Vec<_> = c.adjustments.iter().copied().collect();
                v.sort_unstable_by(f64::total_cmp);
                let m = v[v.len() / 2];
                if v.iter().filter(|u| (**u - m).abs() < 14.).count() * 3 >= v.len() * 2 {
                    c.offset += (m.clamp(-40., 40.) - c.offset).clamp(-4., 4.);
                }
            }
        }
        let c = self.cameras.get_mut(&id).unwrap();
        c.hits.push_back(t);
        while c.hits.len() > 2 {
            c.hits.pop_front();
        }
        while c.hits.front().is_some_and(|&u| t - u > 100.) {
            c.hits.pop_front();
        }
    }
    pub(super) fn draw(&mut self, out: &mut Clip, at: f64, rolling: bool) {
        let Some(mut time) = self.next else { return };
        let delay = if out.estimated { ARCHIVE_DELAY } else { DELAY };
        let until = (at - delay + STEP).min(self.last);
        let mut steps = 0;
        while time <= until && steps < 48 {
            steps += 1;
            let cut = std::mem::take(&mut self.cut)
                || self.last_cut.is_some_and(|t| t <= time && t > time - STEP);
            if cut {
                self.flight = Default::default();
            }
            let mut views = Views::new(&self.cameras);
            let ball = self
                .flight
                .sample(time, &mut self.cameras, self.last_cut, &mut views);
            for (&id, camera) in &self.cameras {
                if camera.suspect {
                    views.tag(id, Views::QUARANTINED);
                }
                if camera.active_at(time) {
                    views.mark(id, Views::ACTIVE);
                }
            }
            out.drift = self.flight.drift || self.cameras.values().any(|c| c.suspect);
            views.drift = out.drift;
            if cut {
                self.shadow = Default::default();
            }
            if !out.estimated
                && let Some((point, true)) = ball
                && let Some(check) = self.shadow.observe(time, point, &self.cameras)
            {
                out.checks.push_back(check);
            }
            let players = self
                .bodies
                .sample(time, &self.cameras, &mut views, out.estimated);
            if out.frames.back().is_none_or(|f| time > f.t) {
                out.frames.push_back(Frame {
                    views,
                    t: time,
                    cut,
                    players,
                    ball: ball.map(|(p, observed)| {
                        let [x, y, z] = stage(p);
                        [x, y, z, if observed { 1. } else { 0.4 }]
                    }),
                    ball_estimated: ball.is_some_and(|x| !x.1),
                });
            }
            time += STEP;
        }
        self.next = Some(time);
        if rolling {
            while out.checks.front().is_some_and(|c| c.time < at - HISTORY) {
                out.checks.pop_front();
            }
            while out.frames.front().is_some_and(|f| f.t < at - HISTORY) {
                out.frames.pop_front();
            }
        }
    }
}
