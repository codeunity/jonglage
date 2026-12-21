use super::*;
const R: f64 = BALL_RADIUS as f64;
#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub t: f64,
    ray: Ray,
    range: f64,
    confidence: f64,
    hit: bool,
}
impl Sample {
    pub fn new(t: f64, b: &Ball, l: &Lens) -> Option<Self> {
        if !(0.002..0.4).contains(&b.r) || !(0.33..=1.).contains(&b.confidence) {
            return None;
        }
        let ray = l.ray(b.x, b.y)?;
        let angle = dot(ray.d, l.rotation[2]);
        let range = R * l.fx / (b.r * l.width as f64 * angle);
        Some(Self {
            t,
            ray,
            range,
            confidence: b.confidence,
            hit: b.hit,
        })
    }
}
#[derive(Clone, Copy)]
struct Reading {
    ray: Ray,
    dt: f64,
    weight: f64,
    id: u32,
    range: f64,
}
fn travel(v: V, dt: f64) -> V {
    add(scale(v, dt), [0., -4.905 * dt * dt, 0.])
}
// Minimize perpendicular distances to timestamped rays. Jointly fit position
// and velocity at query time (velocity units are metres per 50 ms). Gravity
// is known. A weak velocity prior stabilizes short asynchronous observations.
fn fit(data: &[Reading], prior: V, seed: Option<(V, V)>) -> Option<(V, V)> {
    let mut m = [[0.; 7]; 6];
    for a in data {
        let d = a.ray.d;
        let dt = a.dt / 0.05;
        let o = add(a.ray.o, [0., 4.905 * a.dt * a.dt, 0.]);
        let perp = sub(o, scale(d, dot(o, d)));
        let w = a.weight
            * seed.map_or(1., |(p, v)| {
                let err = a.ray.error(add(p, travel(v, a.dt)));
                1. / (1. + (err / 0.06).powi(2))
            });
        for i in 0..6 {
            let s = if i < 3 { 1. } else { dt };
            for j in 0..6 {
                let b = if j < 3 { 1. } else { dt };
                m[i][j] += w * s * b * ((i % 3 == j % 3) as u8 as f64 - d[i % 3] * d[j % 3]);
            }
            m[i][6] += w * s * perp[i % 3];
        }
    }
    for i in 3..6 {
        m[i][i] += 0.12;
        m[i][6] += 0.006 * prior[i - 3];
    }
    for i in 0..6 {
        let k = (i..6).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, k);
        let pivot = m[i][i];
        if pivot.abs() < 1e-5 {
            return None;
        }
        for c in &mut m[i][i..] {
            *c /= pivot;
        }
        let line = m[i];
        for (k, row) in m.iter_mut().enumerate() {
            if k == i {
                continue;
            }
            let b = row[i];
            for (dst, src) in row[i..].iter_mut().zip(&line[i..]) {
                *dst -= b * src;
            }
        }
    }
    let p = [m[0][6], m[1][6], m[2][6]];
    let v = scale([m[3][6], m[4][6], m[5][6]], 20.);
    (valid(p) && norm(v) < 17.).then_some((p, v))
}
fn valid(p: V) -> bool {
    (-0.08..=4.5).contains(&p[1]) && p[0].abs() < 7. && p[2].abs() < 9.
}
#[derive(Default)]
pub(super) struct Flight {
    single: Option<(u32, f64, f64, Ray, V)>,
    last: Option<(f64, V, V)>,
    anchor: Option<(f64, V)>,
    bad: usize,
    good: usize,
    pub drift: bool,
}
impl Flight {
    pub fn sample(
        &mut self,
        t: f64,
        cameras: &mut BTreeMap<u32, Camera>,
        cut: Option<f64>,
        views: &mut Views,
    ) -> Option<(V, bool)> {
        let mut data = Vec::with_capacity(20);
        let mut hit = false;
        for (&id, c) in cameras.iter() {
            for b in c.balls.iter().rev() {
                let time = b.t + c.offset;
                if time < t - 80. {
                    break;
                }
                if time > t + 80. || cut.is_some_and(|u| (time < u) != (t < u)) {
                    continue;
                }
                let dt = (time - t) / 1000.;
                hit |= b.hit && dt.abs() < 0.045;
                data.push(Reading {
                    id,
                    dt,
                    ray: b.ray,
                    range: b.range,
                    weight: b.confidence / (1. + (dt / 0.033).powi(2)),
                });
            }
        }
        let prior = self.last.filter(|(u, _, _)| t - u <= 160.);
        let prediction = prior.map(|(last, p, v)| {
            let dt = (t - last) / 1000.;
            let mut q = add(p, travel(v, dt));
            q[1] = q[1].max(R);
            q
        });
        let vel = prior.map_or([0.; 3], |(_, _, v)| v);
        let mut near = Vec::new();
        for &id in cameras.keys() {
            if let Some(q) = data
                .iter()
                .filter(|q| q.id == id && q.dt.abs() <= 0.034)
                .min_by(|a, b| a.dt.abs().total_cmp(&b.dt.abs()))
            {
                near.push(*q);
                views.tag(id, Views::DETECTION);
            }
        }
        let all = near.clone();
        near.retain(|q| !cameras[&q.id].suspect);
        data.retain(|q| !cameras[&q.id].suspect);
        // Robust initialization resists an isolated false detection in a
        // third view. Reject near-parallel and behind-camera intersections.
        let mut seed = None;
        let mut best = 0.;
        let mut gap = f64::INFINITY;
        for (i, a) in near.iter().enumerate() {
            for b in &near[..i] {
                let corrected = |q: &Reading| Ray {
                    o: sub(q.ray.o, travel(vel, q.dt)),
                    d: q.ray.d,
                };
                let Some((p, err)) = corrected(a).closest(corrected(b)) else {
                    continue;
                };
                gap = gap.min(err);
                if err > 0.21 || !valid(p) {
                    continue;
                }
                let score = near
                    .iter()
                    .map(|q| 1. / (1. + (corrected(q).error(p) / 0.07).powi(2)))
                    .sum::<f64>();
                if score > best {
                    best = score;
                    seed = Some((p, vel));
                }
            }
        }
        if gap.is_finite() {
            if gap > 0.18 {
                self.bad += 1;
                self.good = 0;
            } else if gap < 0.08 {
                self.good += 1;
                self.bad = self.bad.saturating_sub(2);
            }
            if self.bad >= 24 {
                self.drift = true;
            }
            if self.good >= 40 {
                self.drift = false;
                self.bad = 0;
            }
        }
        if near.len() >= 2
            && seed.is_some()
            && !self.drift
            && let Some(initial) = fit(&data, vel, seed)
            && let Some((mut p, mut v)) = fit(&data, vel, Some(initial))
        {
            let support: Vec<_> = near
                .iter()
                .filter(|q| {
                    let point = add(p, travel(v, q.dt));
                    let depth = q.ray.range(point);
                    q.ray.error(point) < 0.075
                        && (0.32..15.).contains(&depth)
                        && (0.36..2.6).contains(&(q.range / depth))
                })
                .collect();
            let baseline = support.iter().any(|a| {
                support.iter().any(|b| {
                    dot(a.ray.d, b.ray.d).abs() < 0.98 && distance(a.ray.o, b.ray.o) > 0.20
                })
            });
            if baseline && prior.is_none_or(|(u, q, _)| distance(q, p) < 0.19 + (t - u) * 0.014) {
                for q in support {
                    views.mark(q.id, Views::BALL);
                }
                // A moved camera can coexist with a perfect pair. Check
                // each ray against consensus and quarantine only that view.
                for q in &all {
                    let error = q.ray.error(add(p, travel(v, q.dt)));
                    let camera = cameras.get_mut(&q.id).unwrap();
                    if error > 0.20 {
                        camera.rejected = camera.rejected.saturating_add(1).min(48);
                    } else if error < 0.08 {
                        camera.rejected = camera.rejected.saturating_sub(2);
                    }
                    if camera.rejected >= 30 {
                        camera.suspect = true;
                    }
                    if camera.rejected == 0 {
                        camera.suspect = false;
                    }
                }
                p[1] = p[1].max(R);
                if let Some((since, a)) = self.anchor
                    && !hit
                    && distance(a, p) < 0.035
                {
                    if t - since >= 230. {
                        p = a;
                        v = [0.; 3];
                    }
                } else {
                    self.anchor = Some((t, p));
                }
                self.last = Some((t, p, v));
                self.single = None;
                return Some((p, true));
            }
        }
        // Never feed this branch to the referee. Depth from apparent radius
        // is noisy, so prefer a recent range and project onto the current ray.
        if let Some(q) = near.iter().max_by(|a, b| a.weight.total_cmp(&b.weight)) {
            let range = prediction.map_or(q.range, |p| q.ray.range(p));
            let mut p = sub(q.ray.at(range), travel(vel, q.dt));
            if valid(p) && range > 0.35 && prediction.is_none_or(|a| distance(a, p) < 0.43) {
                p[1] = p[1].max(R);
                // A few tenths of a pixel of radius noise can look like
                // a large jump along a single ray. Keep this display-only
                // anchor separate from stereo data and velocity fitting.
                if !hit
                    && let Some((id, since, last, ray, anchor)) = self.single
                    && id == q.id
                    && t - last <= 150.
                    && ray.error(p) < 0.027
                    && distance(anchor, p) < 0.17 * range
                {
                    if t - since > 210. {
                        p = anchor;
                    } else {
                        p = mix(anchor, p, 0.18);
                    }
                    self.single = Some((id, since, t, ray, p));
                } else {
                    self.single = Some((q.id, t, t, q.ray, p));
                }
                views.mark(q.id, Views::BALL);
                return Some((p, false));
            }
        }
        if let Some((u, last, _)) = prior
            && t - u < 135.
            && !hit
            && let Some(p) = prediction
            && valid(p)
            && (p[1] > R || last[1] <= R + 0.03)
        {
            return Some((p, false));
        }
        None
    }
}
