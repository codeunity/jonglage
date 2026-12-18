use super::Person;
use std::time::Instant;

struct Body {
    x: f64,
    y: f64,
    size: f64,
    color: [f64; 3],
}

impl Body {
    fn measure(points: &[[f64; 4]], rgba: &[u8], w: usize, h: usize) -> Option<Self> {
        let [a, b, c, d] = [11, 12, 23, 24].map(|i| points[i]);
        if a[2].max(b[2]) < 0.3 || c[2].max(d[2]) < 0.3 {
            return None;
        }
        let (sx, sy) = ((a[0] + b[0]) * w as f64 / 2., (a[1] + b[1]) * h as f64 / 2.);
        let (hx, hy) = ((c[0] + d[0]) * w as f64 / 2., (c[1] + d[1]) * h as f64 / 2.);
        let size = (sx - hx).hypot(sy - hy);
        if size < 9. || sy - hy > size * 0.5 {
            return None;
        }
        // A small median shirt patch distinguishes overlapping players.
        // Store only the three channel medians, never a camera image.
        let px = ((sx * 0.6 + hx * 0.4) as usize).min(w - 1);
        let py = ((sy * 0.6 + hy * 0.4) as usize).min(h - 1);
        let r = ((size * 0.09) as usize).min(8);
        let mut patch = [[0u8; 17 * 17]; 3];
        let mut count = 0;
        for y in py.saturating_sub(r)..=(py + r).min(h - 1) {
            for x in px.saturating_sub(r)..=(px + r).min(w - 1) {
                for i in 0..3 {
                    patch[i][count] = rgba[4 * (y * w + x) + i];
                }
                count += 1;
            }
        }
        let color =
            patch.map(|mut channel| *channel[..count].select_nth_unstable(count / 2).1 as f64);
        Some(Self {
            x: (sx + hx) / 2.,
            y: (sy + hy) / 2.,
            size,
            color,
        })
    }
}

struct Track {
    id: i64,
    last: Instant,
    body: Body,
    vx: f64,
    vy: f64,
}

impl Track {
    fn cost(&self, body: &Body, now: Instant) -> Option<f64> {
        let dt = now.duration_since(self.last).as_secs_f64();
        let dx = body.x - self.body.x - self.vx * dt.min(0.18);
        let dy = body.y - self.body.y - self.vy * dt.min(0.18);
        let distance = 2. * dx.hypot(dy) / (body.size + self.body.size);
        let size = (body.size / self.body.size).ln().abs();
        if distance > (0.78 + dt / 0.35).min(2.2) || size > 0.8 {
            return None;
        }
        let color = (0..3)
            .map(|i| (body.color[i] - self.body.color[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        Some(distance + size * 0.7 + (color / 200.).min(0.85) + dt / 1.8)
    }

    fn update(&mut self, mut body: Body, now: Instant) {
        let dt = now.duration_since(self.last).as_secs_f64().max(0.05);
        self.vx = 0.55 * (body.x - self.body.x) / dt + 0.45 * self.vx;
        self.vy = 0.55 * (body.y - self.body.y) / dt + 0.45 * self.vy;
        for i in 0..3 {
            body.color[i] = 0.2 * body.color[i] + 0.8 * self.body.color[i];
        }
        self.body = body;
        self.last = now;
    }
}

#[derive(Default)]
pub(super) struct Tracks {
    active: Vec<Track>,
    next_id: i64,
    dimensions: (usize, usize),
}

impl Tracks {
    pub fn assign(
        &mut self,
        poses: Vec<Vec<[f64; 4]>>,
        rgba: &[u8],
        w: usize,
        h: usize,
        now: Instant,
    ) -> Vec<Person> {
        if (w, h) != self.dimensions {
            self.dimensions = (w, h);
            self.active.clear();
        }
        self.active
            .retain(|t| now.duration_since(t.last).as_millis() < 1250);
        let mut candidates = Vec::new();
        let mut pairs = Vec::new();
        for points in poses {
            let Some(body) = Body::measure(&points, rgba, w, h) else {
                continue;
            };
            if candidates.iter().any(|(b, _, _): &(Body, _, _)| {
                (b.x - body.x).hypot(b.y - body.y) < 0.28 * b.size.min(body.size)
            }) {
                continue;
            }
            for (i, t) in self.active.iter().enumerate() {
                if let Some(cost) = t.cost(&body, now) {
                    pairs.push((cost, i, candidates.len()));
                }
            }
            candidates.push((body, points, None));
            if candidates.len() == 6 {
                break;
            }
        }
        // Model detection order changes freely. Match each ID at most once.
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut taken = vec![false; self.active.len()];
        for (_, i, j) in pairs {
            if !taken[i] && candidates[j].2.is_none() {
                taken[i] = true;
                candidates[j].2 = Some(i);
            }
        }
        candidates
            .into_iter()
            .map(|(body, landmarks, index)| {
                let id = if let Some(i) = index {
                    self.active[i].update(body, now);
                    self.active[i].id
                } else {
                    self.next_id += 1;
                    self.active.push(Track {
                        id: self.next_id,
                        body,
                        last: now,
                        vx: 0.,
                        vy: 0.,
                    });
                    self.next_id
                };
                Person { id, landmarks }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn player(x: f64) -> Vec<[f64; 4]> {
        let mut points = vec![[x, 0.3, 1., 0.]; 33];
        points[23][1] = 0.5;
        points[24][1] = 0.5;
        points
    }

    #[test]
    fn ids_follow_players_through_reordering_and_short_gaps() {
        let mut tracks = Tracks::default();
        let start = Instant::now();
        let frame = vec![0; 100 * 100 * 4];
        let mut ids = |ms, xs: &[f64]| {
            tracks
                .assign(
                    xs.iter().copied().map(player).collect(),
                    &frame,
                    100,
                    100,
                    start + Duration::from_millis(ms),
                )
                .into_iter()
                .map(|p| p.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(0, &[0.2, 0.8, 0.81]), [1, 2]);
        assert_eq!(ids(100, &[0.78, 0.23]), [2, 1]);
        assert_eq!(ids(400, &[0.28]), [1]);
        assert_eq!(ids(700, &[0.72, 0.3]), [2, 1]);
        assert_eq!(ids(2200, &[0.72]), [3]);
    }
}
