//! Per-camera ball segmentation and connected components. Each camera owns
//! one Wasm instance. Buffer addresses stay stable until the next resize.
use std::cell::RefCell;

const EDGE: usize = 480;
const SAMPLES: usize = 20;
const MAX_PATCHES: usize = 8;

#[derive(Clone, Copy)]
struct Color {
    hue: f64,
    tolerance: f64,
    saturation: f64,
    core: f64,
}

#[derive(Clone, Copy, Default)]
struct Track {
    x: f64,
    y: f64,
    r: f64,
    stationary: bool,
    dx: f64,
    dy: f64,
    dt: f64,
}

#[derive(Default)]
struct Detector {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    mask: Vec<u8>,
    strong: Vec<u8>,
    persistence: Vec<u8>,
    seeds: Vec<usize>,
    queue: Vec<usize>,
    rim: [(f64, f64); SAMPLES],
    result: [f64; 6],
    exclusions: [[f64; 3]; MAX_PATCHES],
    excluded: usize,
}

impl Detector {
    fn resize(&mut self, w: usize, h: usize) {
        assert!(w > 0 && h > 0 && w <= EDGE && h <= EDGE);
        self.width = w;
        self.height = h;
        self.rgba.resize(w * h * 4, 0);
        // A permanently zero one-pixel border makes all four neighbors valid.
        let padded = (w + 2) * (h + 2);
        for plane in [&mut self.mask, &mut self.strong, &mut self.persistence] {
            plane.clear();
            plane.resize(padded, 0);
        }
        self.queue.resize(w * h, 0);
        self.seeds.clear();
        self.seeds.reserve(w * h);
        for (i, sample) in self.rim.iter_mut().enumerate() {
            let angle = std::f64::consts::TAU * i as f64 / SAMPLES as f64;
            *sample = (angle.cos(), angle.sin());
        }
    }

    fn segment(&mut self, color: Color, locked: bool) -> usize {
        let stride = self.width + 2;
        let mut strong_count = 0;
        self.seeds.clear();
        // For the office cyan-blue profiles, red must be the lowest channel.
        let cyan = color.hue - color.tolerance > 140. && color.hue + color.tolerance < 240.;
        for (y, row) in self.rgba.chunks_exact(self.width * 4).enumerate() {
            let start = (y + 1) * stride + 1;
            let span = start..start + self.width;
            let ages = &mut self.persistence[span.clone()];
            let mask = &mut self.mask[span.clone()];
            let strong = &mut self.strong[span];
            for (x, &[r, g, b, _]) in row.as_chunks::<4>().0.iter().enumerate() {
                mask[x] = 0;
                strong[x] = 0;
                let age = ages[x];
                ages[x] = 0;
                if cyan && (r >= g || r >= b) {
                    continue;
                }
                let high = r.max(g).max(b);
                let range = (high - r.min(g).min(b)) as f64;
                if high < 17 || range < high as f64 * 0.48 {
                    continue;
                }
                let angle = if high == b {
                    240. + 60. * (r as f64 - g as f64) / range
                } else if high == g {
                    120. + 60. * (b as f64 - r as f64) / range
                } else {
                    let a = 60. * (g as f64 - b as f64) / range;
                    if a < 0. { a + 360. } else { a }
                };
                // In backlight the unlit side shifts towards dark teal.
                // Keep its outline but require a normally colored core.
                let dim = cyan && high < 110;
                let teal =
                    dim && angle <= color.hue - 4. && angle >= color.hue - color.tolerance - 20.;
                let distance = (angle - color.hue).abs();
                let normal = distance.min(360. - distance) <= color.tolerance;
                if !teal && (!normal || high < 34 || range < high as f64 * color.saturation) {
                    continue;
                }
                self.seeds.push(start + x);
                let core = if dim && (locked || teal) {
                    0.67
                } else {
                    color.core
                };
                if normal && high >= 34 && range >= high as f64 * core {
                    mask[x] = 2;
                    strong[x] = 2;
                    strong_count += 1;
                    ages[x] = (age + 1).min(15);
                } else {
                    mask[x] = 1;
                }
            }
        }
        strong_count
    }

    fn detect(&mut self, color: Color, track: Track) -> bool {
        let strong = self.segment(color, track.r > 0.);
        if self.seeds.len() < 14 {
            return false;
        }
        self.locate(color, track, false)
            || (strong >= 25 && strong != self.seeds.len() && self.locate(color, track, true))
    }

    fn locate(&mut self, color: Color, track: Track, core_only: bool) -> bool {
        let stride = self.width + 2;
        let edge = self.width.max(self.height) as f64;
        let max_side = self.width.min(self.height) as f64 * 0.32;
        let locked = track.r > 0.;
        let moving = locked && !track.stationary;
        let reach = 2. * track.r + edge * (0.015 + 0.0024 * track.dt).min(0.265);
        let outline = Outline {
            rgba: &self.rgba,
            rim: &self.rim,
            width: self.width,
            height: self.height,
            core: color.core,
        };
        let mask = if core_only {
            &mut self.strong
        } else {
            &mut self.mask
        };
        let mut best = 0.;
        // Traversal only touches positive seeds, avoiding another image scan.
        for &seed in &self.seeds {
            if mask[seed] == 0 {
                continue;
            }
            let (mut left, mut right, mut top, mut bottom) = (self.width, 0, self.height, 0);
            let mut size = 1;
            let mut stationary = 0;
            let mut core = usize::from(mask[seed] == 2);
            self.queue[0] = seed;
            mask[seed] = 0;
            let mut cursor = 0;
            while cursor < size {
                let index = self.queue[cursor];
                cursor += 1;
                stationary += usize::from(self.persistence[index] >= 15);
                let x = index % stride - 1;
                let y = index / stride - 1;
                left = left.min(x);
                right = right.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
                for next in [index - 1, index + 1, index - stride, index + stride] {
                    if mask[next] != 0 {
                        core += usize::from(mask[next] == 2);
                        mask[next] = 0;
                        self.queue[size] = next;
                        size += 1;
                    }
                }
            }
            let (size, core) = (size as f64, core as f64);
            if size < 14. || (size < 25. && core < 0.45 * size) {
                continue;
            }
            let w = (right - left + 1) as f64;
            let h = (bottom - top + 1) as f64;
            let aspect = w.min(h) / w.max(h);
            let fill = size / (w * h);
            let min_aspect = if moving {
                0.4
            } else if core > size * 0.45 {
                0.53
            } else {
                0.64
            };
            if (core_only && (aspect < 0.72 || fill < 0.56 || size < 25.))
                || aspect < min_aspect
                || fill < if locked { 0.42 } else { 0.55 }
                || (fill > 0.96 && size > 32.)
                || w.max(h) > max_side
            {
                continue;
            }
            let x = (left + right + 1) as f64 / 2.;
            let y = (top + bottom + 1) as f64 / 2.;
            let r = (w + h) / 4.;
            if self.exclusions[..self.excluded]
                .iter()
                .any(|[u, v, limit]| r <= *limit && (x - u).powi(2) + (y - v).powi(2) < 49.)
            {
                continue;
            }
            // A saturated fold on dark clothing is not a new ball.
            if !locked
                && core_only
                && self.rgba[(y as usize * self.width + x as usize) * 4 + 2] < 70
            {
                continue;
            }
            let (dx, dy) = (x - track.x, y - track.y);
            let near = locked && dx * dx + dy * dy < (track.r * 1.5).powi(2);
            if core / size < (if moving || near { 0.08 } else { 0.27 })
                || (!locked && (r < 2.75 || r > 0.06 * edge))
            {
                continue;
            }
            let distinct = core > size * if moving { 0.51 } else { 0.67 }
                && aspect > if moving { 0.67 } else { 0.8 }
                && fill > 0.55;
            let mut quality = outline.quality(x, y, w, h, distinct);
            // Look beyond a motion-blurred halo, but not a broad denim patch.
            if quality == 0. && core > size * if moving { 0.19 } else { 0.38 } && fill > 0.48 {
                quality = 0.76 * outline.quality(x, y, w * 1.72, h * 1.72, false);
            }
            if quality == 0. {
                continue;
            }
            let shape = aspect * (1. - (fill - std::f64::consts::FRAC_PI_4).abs());
            let mut confidence =
                shape * (0.75 + 0.25 * (size / 65.).min(1.)) * (0.8 + 0.2 * core / size);
            if locked {
                // Allow a kick or bounce to reverse the predicted velocity.
                let ex = (dx - track.dx).abs().min(dx.abs() * 1.12);
                let ey = (dy - track.dy).abs().min(dy.abs() * 1.12);
                let error = (ex * ex + ey * ey).sqrt();
                let ratio = r.min(track.r) / r.max(track.r);
                if error > reach || ratio < if moving { 0.52 } else { 0.61 } {
                    continue;
                }
                confidence = 0.48 * confidence + 0.32 * (1. - error / reach) + 0.2 * ratio;
            }
            let is_still = stationary as f64 > core * 0.85 && core > size * 0.22;
            let priority = confidence * quality + if track.stationary && near { 1. } else { 0. };
            let min_confidence = if core > size * 0.5 && quality == 1. {
                0.43
            } else {
                0.49
            };
            if confidence >= min_confidence && priority > best {
                best = priority;
                self.result = [x, y, r, confidence, u8::from(is_still) as f64, priority];
            }
        }
        best > 0.
    }
}

struct Outline<'a> {
    rgba: &'a [u8],
    rim: &'a [(f64, f64); SAMPLES],
    width: usize,
    height: usize,
    core: f64,
}

impl Outline<'_> {
    fn quality(&self, x: f64, y: f64, w: f64, h: f64, distinct: bool) -> f64 {
        let (mut blue, mut similar, mut visible) = (0., 0., 0.);
        let center = (y as usize * self.width + x as usize) * 4;
        let brightness = self.rgba[center + 2] as f64;
        let saturation = 1. - self.rgba[center] as f64 / brightness.max(1.);
        for &(dx, dy) in self.rim {
            let col = x + dx * (w * 0.68 + 1.);
            let row = y + dy * (h * 0.68 + 1.);
            if col < 0. || row < 0. || col >= self.width as f64 || row >= self.height as f64 {
                continue;
            }
            visible += 1.;
            let offset = (row as usize * self.width + col as usize) * 4;
            let red = self.rgba[offset] as f64;
            let green = self.rgba[offset + 1] as f64;
            let b = self.rgba[offset + 2] as f64;
            if b > 32. && b > red * 1.28 && b >= green * 0.94 && green > red {
                blue += 1.;
                if b > brightness * 0.68 && 1. - red / b > saturation - 0.22 {
                    similar += 1.;
                }
            }
        }
        if blue < visible * 0.45 {
            1.
        } else if distinct
            && brightness > 110.
            && saturation > self.core
            && similar < visible * 0.32
        {
            0.82
        } else {
            0.
        }
    }
}

// Each WebAssembly instance has its own memory and no shared camera state.
thread_local! {
    static CAMERA: RefCell<Detector> = RefCell::default();
}

#[unsafe(no_mangle)]
pub extern "C" fn resize(width: usize, height: usize) -> *mut u8 {
    CAMERA.with_borrow_mut(|camera| {
        camera.resize(width, height);
        camera.rgba.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn persistence() -> *mut u8 {
    CAMERA.with_borrow_mut(|camera| camera.persistence.as_mut_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn result() -> *const f64 {
    CAMERA.with_borrow(|camera| camera.result.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn exclusion_regions() -> *mut [f64; 3] {
    CAMERA.with_borrow_mut(|camera| camera.exclusions.as_mut_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn detect(
    hue: f64,
    tolerance: f64,
    saturation: f64,
    core: f64,
    x: f64,
    y: f64,
    r: f64,
    stationary: bool,
    dx: f64,
    dy: f64,
    dt: f64,
    excluded: usize,
) -> bool {
    CAMERA.with_borrow_mut(|camera| {
        camera.excluded = excluded.min(MAX_PATCHES);
        camera.detect(
            Color {
                hue,
                tolerance,
                saturation,
                core,
            },
            Track {
                x,
                y,
                r,
                stationary,
                dx,
                dy,
                dt,
            },
        )
    })
}

// The phone implements this layer in vision.js, around the same segmentation
// kernel. Native capture owns its detector and never calls the Wasm ABI.
#[cfg(not(target_arch = "wasm32"))]
pub use native::{Detection, NativeDetector};

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::{Color, Detector, MAX_PATCHES, Track};

    pub struct Detection {
        pub x: f64,
        pub y: f64,
        pub r: f64,
        pub confidence: f64,
        pub hit_time: Option<f64>,
    }

    #[derive(Clone, Copy)]
    struct Sample {
        x: f64,
        y: f64,
        r: f64,
        time: f64,
        stationary: bool,
    }

    impl Sample {
        fn distance(self, other: Self) -> f64 {
            (self.x - other.x).hypot(self.y - other.y)
        }
    }

    struct Candidate {
        first: Sample,
        last: f64,
        min: f64,
        max: f64,
        votes: usize,
        visits: usize,
        returns: usize,
    }

    #[derive(Default)]
    struct Motion {
        vx: f64,
        vy: f64,
        falling: bool,
        high: f64,
        low: f64,
        bottom: f64,
        falls: usize,
        rises: usize,
    }

    pub struct NativeDetector {
        image: Detector,
        last: Option<Sample>,
        motion: Motion,
        last_hit: f64,
        candidates: Vec<Candidate>,
        patches: Vec<([f64; 3], f64)>,
        hue: f64,
        initial_hue: f64,
    }

    impl NativeDetector {
        pub fn new(width: usize, height: usize, hue: f64) -> Self {
            let mut image = Detector::default();
            image.resize(width, height);
            Self {
                image,
                last: None,
                motion: Motion::default(),
                last_hit: f64::NEG_INFINITY,
                candidates: vec![],
                patches: vec![],
                hue,
                initial_hue: hue,
            }
        }

        // Preserve the calibrated colour and background across rounds.
        pub fn reset_motion(&mut self) {
            let y = self.last.map_or(0., |p| p.y);
            self.motion = Motion {
                high: y,
                low: y,
                ..Motion::default()
            };
            self.last_hit = f64::NEG_INFINITY;
        }

        pub fn update(&mut self, rgba: &[u8], now: f64) -> Option<Detection> {
            if !now.is_finite() || rgba.len() != self.image.rgba.len() {
                return None;
            }
            if let Some(last) = self.last {
                if now < last.time {
                    self.candidates.clear();
                    self.patches.clear();
                    self.hue = self.initial_hue;
                    self.image.persistence.fill(0);
                }
                if !(0. ..=205.).contains(&(now - last.time)) {
                    self.last = None;
                    self.reset_motion();
                }
            }
            self.patches.retain(|(_, until)| *until >= now);
            let image = &mut self.image;
            image.excluded = self.patches.len();
            for (slot, (patch, _)) in image.exclusions.iter_mut().zip(&self.patches) {
                *slot = *patch;
            }
            let track = self
                .last
                .map(|last| {
                    let dt = now - last.time;
                    Track {
                        x: last.x,
                        y: last.y,
                        r: last.r,
                        stationary: last.stationary,
                        dx: self.motion.vx * dt,
                        dy: self.motion.vy * dt,
                        dt,
                    }
                })
                .unwrap_or_default();
            let color = Color {
                hue: self.hue,
                tolerance: 16.,
                saturation: 0.54,
                core: 0.72,
            };
            image.rgba.copy_from_slice(rgba);
            if !image.detect(color, track) {
                return None;
            }
            let [x, y, r, confidence, stationary, _] = image.result;
            let sample = Sample {
                x,
                y,
                r,
                time: now,
                stationary: stationary != 0.,
            };
            let edge = image.width.max(image.height) as f64;
            let pixel = (y as usize * image.width + x as usize) * 4;
            let (red, green, blue) = (
                rgba[pixel] as f64,
                rgba[pixel + 1] as f64,
                rgba[pixel + 2] as f64,
            );
            let angle = if blue > green && green > red {
                240. + 60. * (red - green) / (blue - red)
            } else {
                0.
            };
            if r <= edge * 0.03 {
                let screen = angle > 211. && (blue > 110. || red > blue * 0.15);
                let reflection =
                    angle > 0. && blue > 80. && red > blue * if angle > 204. { 0.15 } else { 0.3 };
                if self.glare(sample, edge, screen || reflection) {
                    return None;
                }
            }
            if let Some(last) = self.last {
                let distance = sample.distance(last);
                // The segmentation search tolerates blur. A switch between
                // objects must never complete a descent or alter colour.
                if distance > r.max(last.r) * (2.5 + 0.121 * (now - last.time)) {
                    self.last = None;
                } else if (200. ..=205.).contains(&self.initial_hue)
                    && confidence > 0.64
                    && r > edge * 0.011
                    && distance > 0.45 * r
                    && blue > 48.
                    && angle > 0.
                    && red < 0.26 * blue
                {
                    let target = (angle - 6.).clamp(self.initial_hue, self.initial_hue + 7.);
                    self.hue += (target - self.hue) * 0.13;
                }
            }
            let hit_time = self.observe(sample);
            Some(Detection {
                x: x / self.image.width as f64,
                y: y / self.image.height as f64,
                r: r / self.image.width as f64,
                confidence,
                hit_time,
            })
        }
        // A small stationary ball is normal. Require either off-colour
        // reflections or repeated jumps between the same highlights.
        fn glare(&mut self, p: Sample, edge: f64, background: bool) -> bool {
            self.candidates.retain(|c| p.time - c.last <= 600.);
            let i = self
                .candidates
                .iter()
                .position(|c| p.distance(c.first) < 4.)
                .unwrap_or_else(|| {
                    if self.candidates.len() >= 2 * MAX_PATCHES {
                        self.candidates.remove(0);
                    }
                    self.candidates.push(Candidate {
                        first: p,
                        last: p.time,
                        min: p.r,
                        max: p.r,
                        votes: 0,
                        visits: 0,
                        returns: 0,
                    });
                    self.candidates.len() - 1
                });
            let c = &mut self.candidates[i];
            if let Some(last) = self.last
                && c.visits > 0
                && c.last != last.time
                && p.distance(last) > 2. * p.r.max(last.r)
            {
                c.returns += 1;
                if c.returns >= 2 {
                    self.last = None;
                }
            }
            c.visits += 1;
            c.last = p.time;
            c.min = c.min.min(p.r);
            c.max = c.max.max(p.r);
            c.votes += usize::from(background);
            let shimmer = c.max <= edge * 0.017 && c.max - c.min >= 0.75;
            let duration = if shimmer { 520. } else { 900. };
            if c.visits < 7
                || p.time - c.first.time < duration
                || (c.votes * 2 < c.visits && c.returns < 5)
            {
                return false;
            }
            if self.patches.len() >= MAX_PATCHES {
                self.patches.remove(0);
            }
            self.patches
                .push(([c.first.x, c.first.y, c.max * 1.35], p.time + 60_000.));
            self.candidates.remove(i);
            self.last = None;
            self.reset_motion();
            true
        }

        fn observe(&mut self, p: Sample) -> Option<f64> {
            let m = &mut self.motion;
            let Some(last) = self.last.replace(p).filter(|_| !p.stationary) else {
                *m = Motion {
                    high: p.y,
                    low: p.y,
                    ..Motion::default()
                };
                return None;
            };
            let dt = (p.time - last.time).max(1.);
            m.vx = 0.55 * m.vx + 0.45 * (p.x - last.x) / dt;
            m.vy = 0.55 * m.vy + 0.45 * (p.y - last.y) / dt;
            let travel = (p.r * 1.05).max(6.);
            // Y increases down the image. An opening toss alone cannot
            // score. Confirm a reversal over at least two frames each way.
            if !m.falling {
                m.high = m.high.min(p.y);
                if p.y > last.y {
                    m.falls += 1;
                }
                if p.y <= m.high {
                    m.falls = 0;
                }
                if m.falls >= 2 && p.y - m.high >= travel {
                    m.falling = true;
                    m.low = p.y;
                    m.bottom = p.time;
                    m.rises = 0;
                }
                return None;
            }
            if p.y >= m.low {
                m.low = p.y;
                m.bottom = p.time;
                m.rises = 0;
            } else if p.y < last.y {
                m.rises += 1;
            }
            if m.rises < 2 || m.low - p.y < travel {
                return None;
            }
            m.falling = false;
            m.high = p.y;
            m.falls = 0;
            if p.time - self.last_hit < 185. {
                return None;
            }
            self.last_hit = p.time;
            Some(m.bottom)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const CYAN: u32 = 0xfff0b500;

        fn disk(cx: i32, cy: i32, r: i32, color: u32) -> Vec<u8> {
            let mut pixels = vec![0; 480 * 270 * 4];
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx * dx + dy * dy <= r * r {
                        let n = 4 * ((cy + dy) * 480 + cx + dx) as usize;
                        pixels[n..n + 4].copy_from_slice(&color.to_le_bytes());
                    }
                }
            }
            pixels
        }

        #[test]
        fn a_continuous_reversal_preserves_bottom_time_but_a_switch_never_scores() {
            for switch in [false, true] {
                let mut d = NativeDetector::new(480, 270, 191.);
                for (i, y) in [45, 60, 78, 67, 54].into_iter().enumerate() {
                    let x = if i >= 3 && switch { 140 } else { 60 };
                    let ball = d.update(&disk(x, y, 4, CYAN), i as f64 * 100.).unwrap();
                    assert_eq!(ball.hit_time, (i == 4 && !switch).then_some(200.));
                }
            }
        }

        #[test]
        fn ignore_glare_across_rounds_but_keep_a_stationary_ball() {
            for (color, glare) in [(0xff9a5f22, true), (CYAN, false)] {
                let mut d = NativeDetector::new(480, 270, 201.);
                let pixels = disk(460, 48, 10, color);
                assert!(d.update(&pixels, 0.).is_some());
                for i in 1..16 {
                    d.update(&pixels, i as f64 * 80.);
                }
                d.reset_motion();
                assert_eq!(d.update(&pixels, 1320.).is_none(), glare);
                assert!(d.update(&disk(460, 48, 16, CYAN), 1700.).is_some());
                assert!(d.update(&pixels, 63_000.).is_some());
            }
        }

        #[test]
        fn alternation_and_round_changes_cannot_finish_a_prior_descent() {
            let mut d = NativeDetector::new(480, 270, 191.);
            for i in 0..24 {
                let (x, y) = if i % 2 == 0 { (185, 70) } else { (200, 94) };
                let ball = d.update(&disk(x, y, 4, CYAN), i as f64 * 80.);
                assert!(ball.as_ref().is_none_or(|b| b.hit_time.is_none()));
                if i >= 16 {
                    assert!(ball.is_none());
                }
            }
            for (i, y) in [45, 60, 78, 67, 54].into_iter().enumerate() {
                if i == 3 {
                    d.reset_motion();
                }
                let ball = d
                    .update(&disk(100, y, 4, CYAN), 2500. + i as f64 * 80.)
                    .unwrap();
                assert!(ball.hit_time.is_none());
            }
        }
    }
}
