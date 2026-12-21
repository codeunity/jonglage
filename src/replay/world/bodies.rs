//! Cross-view matching runs before any drawing. A baggy outfit, missing
//! colour or a camera-local ID change must not create a different person.
use super::*;
use std::borrow::Cow;

const HOLD_MS: f64 = 850.;
const MIN_HEIGHT: f64 = 0.035;

pub(super) struct PoseSample<'a> {
    time: f64,
    exposure: f64,
    pub(super) players: Cow<'a, [Player]>,
}

impl Camera {
    // Resample matching landmarks on the same exposure timeline as the ball.
    // Never bridge an empty detection, a reused ID across a long gap, or a
    // side swap. This interpolation is excluded from shadow contact evidence.
    pub(super) fn players_at(&self, t: f64) -> Option<PoseSample<'_>> {
        let query = t - self.offset;
        let n = self.poses.partition_point(|(u, _)| *u <= query);
        let before = n.checked_sub(1).map(|i| &self.poses[i]);
        let after = self.poses.get(n);
        let near = before
            .into_iter()
            .chain(after)
            .min_by(|a, b| (a.0 - query).abs().total_cmp(&(b.0 - query).abs()))?;
        // Interpolated frames must not count as separate camera scans when
        // confirming a point outside the normal motion gate.
        // Use the original capture instant. A clock-offset correction
        // between two display frames doesn't produce a new exposure.
        let exposure = near.0;
        if let (Some((a, left)), Some((b, right))) = (before, after)
            && b > a
            && b - a <= 420.
            && !left.is_empty()
            && !right.is_empty()
            && query > a + 0.5
            && query < b - 0.5
        {
            let mut people = near.1.clone();
            let u = (query - a) / (b - a);
            for p in &mut people {
                let Some(l) = left.iter().find(|q| q.id == p.id) else {
                    continue;
                };
                let Some(r) = right.iter().find(|q| q.id == p.id) else {
                    continue;
                };
                if [11, 12, 23, 24].into_iter().any(|i| {
                    match (l.landmarks.get(i), r.landmarks.get(i)) {
                        (Some(x), Some(y)) => (x.x - y.x).hypot(x.y - y.y) > 0.21,
                        _ => true,
                    }
                }) {
                    continue;
                }
                for ((j, x), y) in p.landmarks.iter_mut().zip(&l.landmarks).zip(&r.landmarks) {
                    if x.visibility.min(y.visibility) < 0.38 {
                        continue;
                    }
                    let blend = |a: f64, b: f64| a + (b - a) * u;
                    j.x = blend(x.x, y.x);
                    j.y = blend(x.y, y.y);
                    if let Some((a, b)) = x.z.zip(y.z) {
                        j.z = Some(blend(a, b));
                    }
                }
            }
            return Some(PoseSample {
                time: t,
                exposure,
                players: Cow::Owned(people),
            });
        }
        ((near.0 - query).abs() <= 148.).then_some(PoseSample {
            time: exposure + self.offset,
            exposure,
            players: Cow::Borrowed(&near.1),
        })
    }
}

struct Detection<'a> {
    camera: u32,
    player: &'a Player,
    time: f64,
    exposure: f64,
    hip: Ray,
    shoulders: Ray,
    root: V,
    estimated: [Option<V>; 33],
    rays: [Option<Ray>; 33],
}
impl<'a> Detection<'a> {
    fn new(camera: u32, lens: &Lens, player: &'a Player, scan: &PoseSample<'_>) -> Option<Self> {
        let visible = |i: usize| player.landmarks.get(i).filter(|p| p.visibility >= 0.38);
        let mut rays = [None; 33];
        for i in JOINTS {
            if let Some(p) = visible(i) {
                rays[i] = lens.ray(p.x, p.y);
            }
        }
        let mid = |i: usize| -> Option<Ray> {
            let a = rays[i].or(rays[i + 1])?;
            let b = rays[i + 1].unwrap_or(a);
            let d = add(a.d, b.d);
            Some(Ray {
                o: a.o,
                d: scale(d, 1. / norm(d)),
            })
        };
        let hip = mid(23)?;
        let shoulders = mid(11)?;
        let angular = distance(hip.d, shoulders.d);
        if angular < 0.028 {
            return None;
        }
        let depth = |i: usize| visible(i).and_then(|p| p.z).unwrap_or(0.).clamp(-1.3, 1.3);
        let lean = ((depth(11) + depth(12) - depth(23) - depth(24)) * 0.5).clamp(-0.43, 0.43);
        let mut range = ((0.51_f64.powi(2) - lean * lean).sqrt() / angular).clamp(0.65, 11.);
        // Prefer visible support on the measured floor to assumed stature.
        // Raising a foot must not move the body across the room.
        let feet = [27, 28, 31, 32]
            .into_iter()
            .filter_map(|i| {
                let p = visible(i)?;
                let r = rays[i]?;
                if p.y > 0.987 || p.visibility < 0.55 || r.d[1] > -0.09 {
                    return None;
                }
                let flat = r.at((0.045 - r.o[1]) / r.d[1]);
                let guess = hip.range([flat[0], hip.at(range)[1], flat[2]]);
                ((guess - range).abs() < range * 0.36).then_some(guess)
            })
            .reduce(f64::min);
        if let Some(v) = feet {
            range = 0.37 * range + 0.63 * v;
        }
        let root = hip.at(range);
        if !(-0.6..2.2).contains(&root[1]) {
            return None;
        }
        let estimated = std::array::from_fn(|i| {
            let r = rays[i]?;
            let f = dot(r.d, lens.rotation[2]);
            let z = range * dot(hip.d, lens.rotation[2]) + depth(i);
            let p = r.at(z / f);
            (distance(p, root) < 1.55).then_some(p)
        });
        Some(Self {
            camera,
            player,
            time: scan.time,
            exposure: scan.exposure,
            hip,
            shoulders,
            root,
            estimated,
            rays,
        })
    }
}
#[derive(Default)]
pub(super) struct Bodies {
    tracks: Vec<Track>,
    next: i64,
}
struct Track {
    pose: Skeleton,
    root: V,
    velocity: V,
    time: f64,
    bindings: BTreeMap<u32, i64>,
    last_sample: f64,
    paired_at: f64,
    support: [(u32, i64, f64); MAX_CAMERAS],
    joints: [JointHistory; 33],
}

#[derive(Clone, Copy, Default)]
struct JointHistory {
    accepted: Option<f64>,
    pending: Option<(f64, Xyz)>,
}

struct JointSample {
    point: Xyz,
    exposure: f64,
    views: usize,
}

impl JointHistory {
    // A knee can be missing or rejected while the torso keeps updating.
    // Bound the age of each joint independently of the rest of the pose.
    fn update(
        &mut self,
        old: Option<Xyz>,
        measurement: Option<JointSample>,
        step: Xyz,
        dt: f64,
        now: f64,
    ) -> (Option<Xyz>, usize) {
        let previous = self.pending.take();
        let prior = old.map(|a| {
            let mut p: Xyz = std::array::from_fn(|i| a[i] + step[i]);
            // A downward hip correction cannot pull a foot through the floor.
            p[1] = p[1].max(MIN_HEIGHT as f32);
            p
        });
        let held = prior.filter(|_| self.accepted.is_some_and(|t| now - t < HOLD_MS));
        let Some(JointSample {
            point: p,
            exposure,
            views,
        }) = measurement
        else {
            return (held, 0);
        };
        let Some(a) = prior else {
            self.accepted = Some(now);
            return (Some(p), views);
        };
        let gap = distance(a.map(f64::from), p.map(f64::from));
        // Depth from a single view jumps on a handoff. Slow its correction
        // relative to the moving hip, keeping a paired kick responsive.
        let mut alpha = if views == 1 {
            (dt / (dt + 0.075)).min(2.2 * dt / gap.max(0.001))
        } else {
            dt / (dt + 0.035)
        };
        if gap >= 0.15 + dt * 8. {
            // A bad seed or a fast kick can exceed the normal motion gate
            // for many frames. Require a second, newer observation near the
            // rejected point, then approach it with a bounded step. Give
            // a single view a short grace period for the pair to return.
            self.pending = Some((exposure, p));
            if !previous.is_some_and(|(time, q)| {
                exposure > time
                    && exposure - time <= 250.
                    && (views == 2 || self.accepted.is_some_and(|t| now - t > 130.))
                    && distance(q.map(f64::from), p.map(f64::from)) < 0.21
            }) {
                return (held, 0);
            }
            alpha = alpha.min(2.3 * dt / gap);
        }
        self.accepted = Some(now);
        (
            Some(std::array::from_fn(|i| a[i] + (p[i] - a[i]) * alpha as f32)),
            views,
        )
    }
}
struct Group<'a> {
    views: Vec<Detection<'a>>,
    root: V,
}
impl Group<'_> {
    fn match_cost(&self, d: &Detection, estimated_room: bool) -> Option<(f64, V)> {
        if self.views.iter().any(|a| a.camera == d.camera) {
            return None;
        }
        let mut best = None;
        for a in &self.views {
            let dt = (d.time - a.time).abs();
            if dt > 130. {
                continue;
            }
            let Some((p, err)) = a.hip.closest(d.hip) else {
                continue;
            };
            let prior = distance(a.root, p) + distance(d.root, p);
            if !(0.25..1.45).contains(&p[1])
                || prior > 2.65
                || err > 0.16 + dt * 0.0015
                || (self.views.len() > 1 && distance(self.root, p) > 0.42)
            {
                continue;
            }
            // In an approximate room the hip rays of different people can
            // cross. Their shoulders must also agree on a plausible torso.
            let torso = if estimated_room {
                let Some((q, gap)) = a.shoulders.closest(d.shoulders) else {
                    continue;
                };
                let length = distance(q, p);
                if gap > 0.155 + dt * 0.001 || !(0.32..0.74).contains(&length) || q[1] < p[1] - 0.06
                {
                    continue;
                }
                gap + (length - 0.51).abs() * 0.55
            } else {
                0.
            };
            let cost = err + prior * 0.145 + dt * 0.00055 + torso;
            if best.is_none_or(|(c, _)| cost < c) {
                best = Some((cost, p));
            }
        }
        best
    }
    fn fitted(&self, root: V, i: usize) -> Option<JointSample> {
        let mut best = None;
        let mut single = None;
        for (j, a) in self.views.iter().enumerate() {
            let Some(ray) = a.rays[i] else { continue };
            if let Some(q) = a.estimated[i] {
                let fallback = add(root, sub(q, a.root));
                let quality = a.player.landmarks[i].visibility;
                if single.is_none_or(|(s, _, _)| quality > s) {
                    single = Some((quality, fallback, a.exposure));
                }
            }
            for b in &self.views[..j] {
                let Some(other) = b.rays[i] else { continue };
                let Some((q, err)) = ray.closest(other) else {
                    continue;
                };
                let dt = (a.time - b.time).abs();
                if dt > 105. || err > 0.13 + 0.001 * dt || distance(q, root) > 1.42 || q[1] < -0.12
                {
                    continue;
                }
                let score = err + dt * 0.001 + 0.1 * dot(ray.d, other.d).abs();
                if best.is_none_or(|(s, _, _)| score < s) {
                    best = Some((score, q, a.exposure.max(b.exposure)));
                }
            }
        }
        let (_, mut p, exposure) = best.or(single)?;
        p[1] = p[1].max(MIN_HEIGHT);
        Some(JointSample {
            point: stage(p),
            exposure,
            views: if best.is_some() { 2 } else { 1 },
        })
    }
}
fn lock_kit(avatar: &mut Skeleton, p: &Player) {
    let kit = avatar.appearance.get_or_insert(Appearance {
        shirt: None,
        pants: None,
        shoes: None,
        long_sleeves: None,
        long_pants: None,
        build: None,
        height: None,
    });
    if let Some(a) = &p.appearance {
        kit.shirt = kit.shirt.or(a.shirt);
        kit.pants = kit.pants.or(a.pants);
        kit.shoes = kit.shoes.or(a.shoes);
        kit.long_sleeves = kit.long_sleeves.or(a.long_sleeves);
        kit.long_pants = kit.long_pants.or(a.long_pants);
        kit.build = kit.build.or(a.build);
        kit.height = kit.height.or(a.height);
    }
    kit.shirt = kit.shirt.or_else(|| p.shirt.map(|s| s.map(|v| v as u8)));
    avatar.color = kit.shirt.map(people::cloth);
}
impl Bodies {
    pub(super) fn sample(
        &mut self,
        t: f64,
        cameras: &BTreeMap<u32, Camera>,
        views: &mut Views,
        estimated_room: bool,
    ) -> Vec<Skeleton> {
        let observations = cameras
            .iter()
            // In a recovered take, motion of the cameras was handled by
            // separate fits. A false ball lock need not hide valid bodies.
            .filter(|(_, c)| estimated_room || !c.suspect)
            .filter_map(|(&id, c)| Some((id, c, c.players_at(t)?)))
            .collect::<Vec<_>>();
        let mut groups: Vec<Group> = vec![];
        self.tracks.retain(|p| t - p.time < 2100.);
        for (id, c, scan) in &observations {
            for d in scan
                .players
                .iter()
                .filter_map(|p| Detection::new(*id, &c.lens, p, scan))
            {
                let choice = groups
                    .iter()
                    .enumerate()
                    .filter_map(|(i, g)| {
                        g.match_cost(&d, estimated_room)
                            .map(|(cost, p)| (cost, i, p))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, i, p)) = choice {
                    let g = &mut groups[i];
                    g.root = if g.views.len() == 1 {
                        p
                    } else {
                        mix(g.root, p, 0.4)
                    };
                    g.views.push(d);
                } else {
                    groups.push(Group {
                        root: d.root,
                        views: vec![d],
                    });
                }
            }
        }
        groups.sort_by_key(|g| std::cmp::Reverse(g.views.len()));
        let mut used = vec![false; self.tracks.len()];
        for g in groups {
            let sample = g.views.iter().map(|d| d.time).reduce(f64::max).unwrap();
            let mono = g.views.len() == 1;
            let binding = |track: &Track| {
                g.views
                    .iter()
                    .any(|d| track.bindings.get(&d.camera) == Some(&d.player.id))
            };
            if estimated_room
                && mono
                && self
                    .tracks
                    .iter()
                    .enumerate()
                    .any(|(i, p)| used[i] && (binding(p) || g.views[0].hip.error(p.root) < 0.17))
            {
                continue;
            }
            let matched = self
                .tracks
                .iter()
                .enumerate()
                .filter(|(i, _)| !used[*i])
                .filter_map(|(i, track)| {
                    let dt = (t - track.time).max(0.) * 0.001;
                    let pred = add(track.root, scale(track.velocity, dt.min(0.35)));
                    let distance = distance(g.root, pred);
                    let same = binding(track);
                    if estimated_room && mono {
                        // Do not let one camera sustain a false match indefinitely.
                        // A new local ID also needs to agree on depth.
                        if t - track.paired_at > 6000.
                            || (!same && (g.views[0].hip.error(pred) > 0.21 || distance > 0.85))
                        {
                            return None;
                        }
                    }
                    let cost = if mono {
                        let weight = if estimated_room && same { 0.10 } else { 0.25 };
                        distance.min(g.views[0].hip.error(pred) + weight * distance)
                    } else {
                        distance
                    };
                    (cost < 0.39 + dt.min(0.7) * 1.6 + if same { 0.33 } else { 0. })
                        .then_some((cost - if same { 0.18 } else { 0. }, i))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, i)| i);
            let i = if let Some(i) = matched {
                i
            } else {
                // In an inferred room, an isolated depth guess can place a
                // second copy of the same player metres from the first one.
                // One camera can maintain a known track, two establish it.
                if estimated_room
                    && (mono
                        || self.tracks.iter().any(|p| {
                            t - p.time < 450. && (distance(p.root, g.root) < 0.45 || binding(p))
                        }))
                {
                    continue;
                }
                if self.tracks.len() >= 12
                    || !(0.20..1.48).contains(&g.root[1])
                    || self.tracks.iter().enumerate().any(|(i, p)| {
                        used[i]
                            && (distance(p.root, g.root) < 0.26
                                || (mono
                                    && g.views[0].hip.error(p.root) < 0.23
                                    && distance(p.root, g.root) < 1.3))
                    })
                {
                    continue;
                }
                self.next += 1;
                self.tracks.push(Track {
                    pose: Skeleton {
                        id: self.next,
                        k: vec![],
                        color: None,
                        appearance: None,
                        faded: false,
                    },
                    root: g.root,
                    velocity: [0.; 3],
                    time: t,
                    bindings: BTreeMap::new(),
                    last_sample: f64::NEG_INFINITY,
                    paired_at: t,
                    support: [(0, 0, f64::NEG_INFINITY); MAX_CAMERAS],
                    joints: [JointHistory::default(); 33],
                });
                used.push(false);
                self.tracks.len() - 1
            };
            used[i] = true;
            let track = &mut self.tracks[i];
            if !mono {
                track.paired_at = t;
            }
            for d in &g.views {
                track.bindings.insert(d.camera, d.player.id);
                lock_kit(&mut track.pose, d.player);
            }
            if sample <= track.last_sample {
                // Repeated samples may still support the current pose. A
                // late detection that never entered the fit cannot claim it.
                let mut count = 0;
                for d in &g.views {
                    if t - track.time < HOLD_MS
                        && track.support.contains(&(d.camera, d.player.id, d.time))
                    {
                        views.mark(d.camera, Views::PEOPLE);
                        count += 1;
                    }
                }
                views.paired += u8::from(count >= 2);
                views.single += u8::from(count == 1);
                continue;
            }
            let dt = ((t - track.time) / 1000.).max(0.033);
            let mut target = g.root;
            if mono && track.last_sample.is_finite() {
                let ray = g.views[0].hip;
                let mut range = ray.range(track.root);
                if estimated_room && ray.d[1].abs() > 0.35 {
                    // A ceiling camera sees a foreshortened torso. Preserve
                    // the most recently triangulated hip height along its ray.
                    range = (track.root[1] - ray.o[1]) / ray.d[1];
                }
                target = mix(
                    ray.at(range),
                    target,
                    if estimated_room { 0.035 } else { 0.16 },
                );
                if estimated_room {
                    target[1] = target[1].clamp(0.25, 1.28);
                }
            }
            let delta = sub(target, track.root);
            let step = scale(
                delta,
                ((dt * 3.5 + 0.045) / norm(delta).max(0.001)).min(1.) * dt / (dt + 0.038),
            );
            track.velocity = mix(track.velocity, scale(step, 1. / dt), 0.45);
            track.root = add(track.root, step);
            views.paired += u8::from(!mono);
            views.single += u8::from(mono);
            let mut pose = vec![None; 33];
            let shift = [step[0] as f32, step[1] as f32, -step[2] as f32];
            for i in JOINTS {
                let (point, support) = track.joints[i].update(
                    track.pose.k.get(i).copied().flatten(),
                    g.fitted(track.root, i),
                    shift,
                    dt,
                    t,
                );
                pose[i] = point;
                views.joints[support] += 1;
            }
            track.pose.k = pose;
            track.time = t;
            track.last_sample = sample;
            track.support.fill((0, 0, f64::NEG_INFINITY));
            for (slot, d) in track.support.iter_mut().zip(&g.views) {
                *slot = (d.camera, d.player.id, d.time);
                views.mark(d.camera, Views::PEOPLE);
            }
        }
        self.tracks
            .iter()
            .filter(|p| t - p.time < HOLD_MS)
            .map(|track| {
                let mut p = track.pose.clone();
                // A stalled camera can leave the whole pose on hold. Do not
                // restart a previously missing joint's lifetime at that point.
                for i in JOINTS {
                    if track.joints[i]
                        .accepted
                        .is_some_and(|last| t - last >= HOLD_MS)
                    {
                        p.k[i] = None;
                    }
                }
                p.faded = t - track.time > 480.;
                p
            })
            .collect()
    }
}

// Preserve outfits through round resets and an occasional missed phone
// scan even in old recordings, where no common room reference exists.
#[derive(Clone, Default)]
pub(in crate::replay) struct LocalPeople(Vec<(f64, Skeleton)>);
impl LocalPeople {
    pub(in crate::replay) fn update(&mut self, people: &mut Vec<Skeleton>, t: f64) {
        self.0.retain(|(last, _)| t - last <= 1400.);
        let centre =
            |p: &Skeleton| -> Option<V> { Some(p.k.get(23)?.or(*p.k.get(24)?)?.map(|x| x as f64)) };
        let mut next = Vec::new();
        for p in people.iter_mut() {
            let Some(root) = centre(p) else { continue };
            let near = self
                .0
                .iter()
                .enumerate()
                .filter_map(|(i, (u, old))| {
                    let elapsed = (t - u).max(0.);
                    let d = distance(centre(old)?, root);
                    let same = p.id == old.id;
                    (d < if same {
                        0.52 + elapsed * 0.003
                    } else {
                        0.24 + elapsed.min(400.) * 0.0004
                    })
                    .then_some((if same { d * 0.35 } else { d }, i))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, i)) = near {
                let (_, mut old) = self.0.swap_remove(i);
                p.color = old.color.or(p.color);
                if let Some(ref mut a) = old.appearance {
                    if let Some(b) = p.appearance.as_ref() {
                        a.shirt = a.shirt.or(b.shirt);
                        a.pants = a.pants.or(b.pants);
                        a.shoes = a.shoes.or(b.shoes);
                        a.long_sleeves = a.long_sleeves.or(b.long_sleeves);
                        a.long_pants = a.long_pants.or(b.long_pants);
                        a.build = a.build.or(b.build);
                        a.height = a.height.or(b.height);
                    }
                    p.appearance = old.appearance;
                }
            }
            next.push((t, p.clone()));
        }
        for (u, p) in self.0.drain(..) {
            if next.len() >= 12 || next.iter().any(|(_, a)| p.id == a.id) {
                continue;
            }
            if t - u < 530. && people.len() < 6 {
                let mut held = p.clone();
                held.faded = t - u > 390.;
                people.push(held);
            }
            next.push((u, p));
        }
        self.0 = next;
    }
}
