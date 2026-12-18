use super::Person;
use std::time::Instant;

const MAX_PLAYERS: usize = 6;

struct Body {
    x: f64,
    y: f64,
    size: f64,
    color: Option<[f64; 3]>,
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
        // Avoid sampling the background for a clipped or occluded torso.
        let px = (sx * 0.6 + hx * 0.4) as usize;
        let py = (sy * 0.6 + hy * 0.4) as usize;
        let r = ((size * 0.09) as usize).min(8);
        let visible = [a, b, c, d].iter().all(|p| p[2] >= 0.55);
        let color = (visible && px >= r && py >= r && px + r < w && py + r < h)
            .then(|| Self::shirt(rgba, w, px, py, r));
        Some(Self {
            x: (sx + hx) / 2.,
            y: (sy + hy) / 2.,
            size,
            color,
        })
    }

    fn shirt(rgba: &[u8], w: usize, px: usize, py: usize, r: usize) -> [f64; 3] {
        let mut patch = [[0u8; 17 * 17]; 3];
        let mut count = 0;
        for y in py - r..=py + r {
            for x in px - r..=px + r {
                for i in 0..3 {
                    patch[i][count] = rgba[4 * (y * w + x) + i];
                }
                count += 1;
            }
        }
        patch.map(|mut channel| *channel[..count].select_nth_unstable(count / 2).1 as f64)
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
        let color = body.color.zip(self.body.color).map_or(0., |(a, b)| {
            (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
        });
        Some(distance + size * 0.7 + (color / 200.).min(0.85) + dt / 1.8)
    }

    fn update(&mut self, mut body: Body, now: Instant) {
        let dt = now.duration_since(self.last).as_secs_f64().max(0.05);
        self.vx = 0.55 * (body.x - self.body.x) / dt + 0.45 * self.vx;
        self.vy = 0.55 * (body.y - self.body.y) / dt + 0.45 * self.vy;
        if let Some(old) = self.body.color {
            body.color = Some(body.color.map_or(old, |rgb| {
                std::array::from_fn(|i| 0.2 * rgb[i] + 0.8 * old[i])
            }));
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
    // At crossings, the nearest pair can steal the only viable ID of
    // another player. Find the lowest total cost for the largest feasible
    // set. A bit per detection bounds the search to at most 64 states.
    fn matches(
        &self,
        candidates: &[(Body, Vec<[f64; 4]>)],
        now: Instant,
    ) -> [Option<usize>; MAX_PLAYERS] {
        let count = 1usize << candidates.len();
        if count == 1 || self.active.is_empty() {
            return [None; MAX_PLAYERS];
        }
        let mut states = vec![(f64::INFINITY, [None; MAX_PLAYERS]); count];
        states[0].0 = 0.;
        for (i, track) in self.active.iter().enumerate() {
            let mut costs = [None; MAX_PLAYERS];
            for (slot, (body, _)) in costs.iter_mut().zip(candidates) {
                *slot = track.cost(body, now);
            }
            // Descending masks ensure this ID can be used only once.
            for mask in (0..count).rev() {
                let (total, ids) = states[mask];
                if !total.is_finite() {
                    continue;
                }
                for (j, cost) in costs.iter().enumerate() {
                    let Some(cost) = cost else { continue };
                    let next = mask | (1 << j);
                    if next != mask && total + cost < states[next].0 {
                        states[next] = (total + cost, ids);
                        states[next].1[j] = Some(i);
                    }
                }
            }
        }
        let mut best = 0usize;
        for mask in 1..count {
            if states[mask].0.is_finite()
                && (mask.count_ones() > best.count_ones()
                    || (mask.count_ones() == best.count_ones() && states[mask].0 < states[best].0))
            {
                best = mask;
            }
        }
        states[best].1
    }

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
        for points in poses {
            let Some(body) = Body::measure(&points, rgba, w, h) else {
                continue;
            };
            if candidates.iter().any(|(b, _): &(Body, _)| {
                (b.x - body.x).hypot(b.y - body.y) < 0.28 * b.size.min(body.size)
            }) {
                continue;
            }
            candidates.push((body, points));
            if candidates.len() == MAX_PLAYERS {
                break;
            }
        }
        let matches = self.matches(&candidates, now);
        candidates
            .into_iter()
            .zip(matches)
            .map(|((body, landmarks), index)| {
                let track = if let Some(i) = index {
                    self.active[i].update(body, now);
                    &self.active[i]
                } else {
                    self.next_id += 1;
                    self.active.push(Track {
                        id: self.next_id,
                        body,
                        last: now,
                        vx: 0.,
                        vy: 0.,
                    });
                    self.active.last().unwrap()
                };
                Person {
                    id: track.id,
                    shirt: track.body.color,
                    landmarks,
                }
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

    #[test]
    fn a_close_pair_cannot_steal_another_players_only_match() {
        let mut tracks = Tracks::default();
        let start = Instant::now();
        let frame = vec![0; 100 * 100 * 4];
        tracks.assign(vec![player(0.3), player(0.6)], &frame, 100, 100, start);
        // 0.43 is nearer to the first player, but 0.15 has no viable
        // match besides the first player.
        let next = tracks.assign(
            vec![player(0.43), player(0.15)],
            &frame,
            100,
            100,
            start + Duration::from_millis(100),
        );
        assert_eq!([next[0].id, next[1].id], [2, 1]);
    }

    #[test]
    fn shirt_uses_medians_and_survives_a_brief_occlusion_but_expires_with_the_track() {
        let mut tracks = Tracks::default();
        let start = Instant::now();
        let mut frame = [30, 75, 120, 255].repeat(100 * 100);
        frame[4 * (38 * 100 + 50)..4 * (38 * 100 + 51)].copy_from_slice(&[0, 190, 255, 255]);
        let people = tracks.assign(vec![player(0.5)], &frame, 100, 100, start);
        assert_eq!(people[0].shirt, Some([30., 75., 120.]));
        let mut clipped = player(0.5);
        clipped[11][2] = 0.;
        frame.fill(0);
        let people = tracks.assign(
            vec![clipped.clone()],
            &frame,
            100,
            100,
            start + Duration::from_millis(100),
        );
        assert_eq!(people[0].shirt, Some([30., 75., 120.]));
        let people = tracks.assign(
            vec![clipped],
            &frame,
            100,
            100,
            start + Duration::from_millis(1500),
        );
        assert_eq!(people[0].shirt, None);
        assert_eq!(people[0].id, 2);
    }
}
