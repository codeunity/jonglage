//! Display-only colour and clothing estimates for the laptop. Matches the
//! phone sampler in public/outfit.js. Only the patch medians persist per
//! track and all reads happen on the pose worker, on its own input frame.
use super::{HEIGHT, WIDTH};
use crate::packets::Appearance;
use jonglage_pose::Person;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

type Rgb = [u8; 3];
type Joint = [f64; 4];

#[derive(Default)]
pub(super) struct Outfits(HashMap<i64, Track>);

#[derive(Default)]
struct Track {
    sampled: Option<Instant>,
    shirt: Colors,
    pants: Colors,
    shoes: Colors,
    sleeves: Vote,
    trousers: Vote,
    build: Option<f64>,
    height: Option<f64>,
}

fn median(colors: &mut [Rgb]) -> Option<Rgb> {
    if colors.is_empty() {
        return None;
    }
    Some(std::array::from_fn(|c| {
        colors
            .select_nth_unstable_by_key(colors.len() / 2, |rgb| rgb[c])
            .1[c]
    }))
}

#[derive(Default)]
struct Colors {
    history: [Rgb; 7],
    count: usize,
}

impl Colors {
    fn add(&mut self, color: Option<Rgb>) {
        if let Some(rgb) = color {
            self.history[self.count % self.history.len()] = rgb;
            self.count += 1;
        }
    }

    fn get(&self) -> Option<Rgb> {
        let mut colors = self.history;
        median(&mut colors[..self.count.min(self.history.len())])
    }
}

#[derive(Default)]
struct Vote {
    score: i8,
    result: Option<bool>,
}

impl Vote {
    fn add(&mut self, garment: Option<Rgb>, limb: Option<Rgb>) {
        let (Some(a), Some(b)) = (garment, limb) else {
            return;
        };
        // Allow a shadow over the lower limb. Wait for two matching
        // observations before switching the sleeve or trouser length.
        let sum = |rgb: Rgb| rgb.into_iter().map(f64::from).sum::<f64>() + 1.;
        let light = (sum(b) / sum(a)).clamp(0.72, 1.3);
        let d = distance(a, b, light);
        let vote = if d < 35. {
            1
        } else if d > 65. {
            -1
        } else {
            0
        };
        self.score = (self.score + vote).clamp(-4, 4);
        if self.score.abs() >= 2 {
            self.result = Some(self.score > 0)
        }
    }
}

fn distance(a: Rgb, b: Rgb, light: f64) -> f64 {
    (0..3)
        .map(|i| (f64::from(a[i]) * light - f64::from(b[i])).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn patch(pixels: &[u8], x: f64, y: f64, radius: f64) -> Option<Rgb> {
    let r = (radius as usize).min(8);
    let x = (x.round() as usize).checked_sub(r)?;
    let y = (y.round() as usize).checked_sub(r)?;
    let side = 2 * r + 1;
    if x > WIDTH - side || y > HEIGHT - side {
        return None;
    }
    let mut samples = [[0; 3]; 17 * 17];
    for j in 0..side {
        let start = 4 * ((j + y) * WIDTH + x);
        for i in 0..side {
            samples[j * side + i].copy_from_slice(&pixels[start + i * 4..start + i * 4 + 3]);
        }
    }
    median(&mut samples[..side * side])
}

fn shoe(pixels: &[u8], ankle: Joint, toe: Joint, size: f64) -> Option<Rgb> {
    let (dx, dy) = (toe[0] - ankle[0], toe[1] - ankle[1]);
    if ankle[2].min(toe[2]) < 0.72
        || dx.hypot(dy) < size * 0.08
        || toe[1] > HEIGHT as f64 - size * 0.05
    {
        return None;
    }
    let (x, y) = (ankle[0] + dx * 0.6, ankle[1] + dy * 0.6);
    let read = |x, y| patch(pixels, x, y, size * 0.032);
    let sides = [-0.21, 0.21].map(|s| read(x + size * s, y));
    // Both ankle and toe can fall on floor pixels. Choose an instep
    // colour only if it contrasts with the surrounding floor.
    let mut best = None;
    let mut contrast = 45.;
    for t in [0., 0.21, -0.24] {
        let Some(rgb) = read(x + dx * t, y + dy * t) else {
            continue;
        };
        if let Some(d) = sides
            .iter()
            .flatten()
            .map(|bg| distance(rgb, *bg, 1.))
            .reduce(f64::min)
            && d > contrast
        {
            best = Some(rgb);
            contrast = d;
        }
    }
    best
}

impl Track {
    fn sample(&mut self, p: &Person, pixels: &[u8]) {
        let point = |i: usize| {
            let [x, y, v, z] = p.landmarks[i];
            [x * WIDTH as f64, y * HEIGHT as f64, v, z]
        };
        let [a, b, c, d] = [11, 12, 23, 24].map(point);
        let dy = (c[1] + d[1] - a[1] - b[1]) * 0.5;
        let size = dy.hypot((a[0] + b[0] - c[0] - d[0]) * 0.5);
        if size < 16. || dy < size * 0.45 {
            return;
        }
        if [a, b, c, d].iter().all(|q| q[2] >= 0.55) {
            let mut tops = [[0; 3]; 5];
            let mut n = 0;
            for (t, f) in [
                (0.5, 0.4),
                (0.28, 0.2),
                (0.72, 0.2),
                (0.28, 0.67),
                (0.72, 0.67),
            ] {
                let at = |i: usize| {
                    (1. - f) * ((1. - t) * a[i] + t * b[i]) + f * ((1. - t) * c[i] + t * d[i])
                };
                if let Some(rgb) = patch(pixels, at(0), at(1), size * 0.06) {
                    tops[n] = rgb;
                    n += 1;
                }
            }
            self.shirt.add(median(&mut tops[..n]));
            if dy > 0.93 * size {
                self.proportions(size, [a, b, c, d], point);
            }
        }
        let sample = |i: usize, f: f64, r: f64| {
            let (a, b) = (point(i), point(i + 2));
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            if a[2].min(b[2]) < 0.55 || dx.hypot(dy) < 2. * r * size {
                return None;
            }
            patch(pixels, a[0] + f * dx, a[1] + f * dy, r * size)
        };
        for side in [0, 1] {
            let thigh = sample(23 + side, 0.35, 0.065);
            self.pants.add(thigh);
            self.shoes
                .add(shoe(pixels, point(27 + side), point(31 + side), size));
            self.trousers.add(thigh, sample(25 + side, 0.34, 0.045));
            self.sleeves
                .add(self.shirt.get(), sample(13 + side, 0.48, 0.04));
        }
    }

    fn proportions(&mut self, size: f64, [a, b, c, d]: [Joint; 4], point: impl Fn(usize) -> Joint) {
        let update = |old: &mut Option<f64>, value: f64| {
            let filtered = old.map_or(value, |x| x * 0.85 + value * 0.15);
            *old = Some((filtered * 1000.).round() / 1000.);
        };
        if (a[0] - b[0]).abs() > size * 0.47 && (a[1] - b[1]).abs() < size * 0.22 {
            let span = |u: Joint, v: Joint| ((u[0] - v[0]) / size).hypot((u[3] - v[3]) / 0.51);
            update(
                &mut self.build,
                (0.7 * span(a, b) / 0.65 + 0.3 * span(c, d) / 0.39).clamp(0.82, 1.2),
            );
        }
        let straight = |u: Joint, v: Joint| {
            v[2] >= 0.55 && v[1] - u[1] > size * 0.5 && (v[0] - u[0]).abs() < size * 0.28
        };
        let mut leg = 0_f64;
        for side in [0, 1] {
            let [hip, knee, ankle] = [23, 25, 27].map(|i| point(i + side));
            if straight(hip, knee) && straight(knee, ankle) {
                leg = leg.max((ankle[1] - hip[1]) / size);
            }
        }
        if (1.15..1.95).contains(&leg) {
            update(&mut self.height, ((leg + 1.6) / 3.1).clamp(0.9, 1.1));
        }
    }
}

impl Outfits {
    pub(super) fn observe(
        &mut self,
        p: &Person,
        pixels: &[u8],
        now: Instant,
    ) -> Option<Appearance> {
        self.0.retain(|_, track| {
            track
                .sampled
                .is_some_and(|last| now.duration_since(last) < Duration::from_millis(1500))
        });
        let track = self.0.entry(p.id).or_default();
        if track
            .sampled
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(180))
        {
            track.sampled = Some(now);
            track.sample(p, pixels);
        }
        let shirt = track
            .shirt
            .get()
            .or_else(|| p.shirt.map(|rgb| rgb.map(|c| c.round() as u8)));
        let pants = track.pants.get();
        let shoes = track.shoes.get();
        if shirt.is_none() && pants.is_none() && shoes.is_none() {
            return None;
        }
        Some(Appearance {
            shirt,
            pants,
            shoes,
            long_pants: track.trousers.result,
            long_sleeves: track.sleeves.result,
            build: track.build,
            height: track.height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TOP: Rgb = [18, 55, 47];
    const LEG: Rgb = [190, 153, 109];
    const SHOE: Rgb = [14, 16, 19];
    const LIGHT: Rgb = [232, 232, 223];

    fn person() -> Person {
        let mut landmarks = vec![[0.; 4]; 33];
        for i in [0, 1] {
            let sign = if i == 0 { -1. } else { 1. };
            for (j, x, y) in [
                (11, 26., 30.),
                (13, 50., 75.),
                (15, 50., 118.),
                (23, 15.6, 110.),
                (25, 16., 170.),
                (27, 16., 230.),
                (31, 28., 241.),
            ] {
                landmarks[j + i] = [(240. + sign * x) / WIDTH as f64, y / HEIGHT as f64, 1., 0.];
            }
        }
        Person {
            id: 1,
            landmarks,
            shirt: Some(LIGHT.map(f64::from)),
        }
    }
    fn image(arm: Rgb, shin: Rgb, shoe: Rgb) -> Vec<u8> {
        let mut pixels = vec![255; WIDTH * HEIGHT * 4];
        for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (i % WIDTH).abs_diff(240);
            let y = i / WIDTH;
            let rgb = if y > 215 {
                if (15..=31).contains(&x) { shoe } else { LEG }
            } else if x > 37 {
                arm
            } else if y < 110 {
                if x < 6 && (55..70).contains(&y) {
                    LIGHT
                } else {
                    TOP
                }
            } else if y < 170 {
                LEG
            } else {
                shin
            };
            p[..3].copy_from_slice(&rgb);
        }
        pixels
    }

    #[test]
    fn native_clothing_survives_a_logo_and_does_not_change_the_matching_shirt() {
        let p = person();
        let now = Instant::now();
        let mut tracks = Outfits::default();
        let kit = tracks.observe(&p, &image(TOP, LEG, SHOE), now).unwrap();
        assert_eq!(
            (kit.shirt, kit.pants, kit.shoes),
            (Some(TOP), Some(LEG), Some(SHOE))
        );
        assert_eq!((kit.long_sleeves, kit.long_pants), (Some(true), Some(true)));
        assert_eq!((kit.build, kit.height), (Some(1.), Some(1.)));
        assert_eq!(p.shirt, Some(LIGHT.map(f64::from)));
        let copy: Appearance = serde_json::from_slice(&serde_json::to_vec(&kit).unwrap()).unwrap();
        assert_eq!(copy.pants, kit.pants);
        let short = Outfits::default()
            .observe(&p, &image(LEG, SHOE, LIGHT), now)
            .unwrap();
        assert_eq!(
            (short.long_sleeves, short.long_pants),
            (Some(false), Some(false))
        );
        assert_eq!(short.shoes, Some(LIGHT));
    }

    #[test]
    fn occlusion_does_not_replace_a_tracks_clothes_or_transfer_them_to_a_new_player() {
        let mut p = person();
        let mut tracks = Outfits::default();
        let now = Instant::now();
        let clear = image(TOP, LEG, SHOE);
        let blocked = image(LEG, SHOE, LIGHT);
        for ms in [0, 200, 400] {
            tracks.observe(&p, &clear, now + Duration::from_millis(ms));
        }
        let kit = tracks
            .observe(&p, &blocked, now + Duration::from_millis(600))
            .unwrap();
        assert_eq!(kit.shoes, Some(SHOE));
        for pt in &mut p.landmarks[25..] {
            pt[2] = 0.;
        }
        assert_eq!(
            tracks
                .observe(&p, &blocked, now + Duration::from_millis(800))
                .unwrap()
                .shoes,
            Some(SHOE)
        );
        p.id = 2;
        let new = tracks
            .observe(&p, &blocked, now + Duration::from_millis(850))
            .unwrap();
        assert!(new.pants.is_none() && new.shoes.is_none() && new.long_pants.is_none());
        p.id = 1;
        let stale = tracks
            .observe(&p, &blocked, now + Duration::from_secs(3))
            .unwrap();
        assert!(stale.pants.is_none() && stale.shoes.is_none());
        assert_eq!(tracks.0.len(), 1);
    }
}
