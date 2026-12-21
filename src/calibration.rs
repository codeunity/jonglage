//! OpenCV world-to-camera calibration. Positions in metres, Y up. Only
//! geometry (never a device identifier or still) travels with a recording.
use crate::relay::Profile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type V = [f64; 3];
pub fn dot(a: V, b: V) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
pub fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}
pub fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
pub fn scale(a: V, b: f64) -> V {
    a.map(|x| x * b)
}
pub fn norm(a: V) -> f64 {
    dot(a, a).sqrt()
}
pub fn distance(a: V, b: V) -> f64 {
    norm(sub(a, b))
}
pub fn mix(a: V, b: V, t: f64) -> V {
    add(a, scale(sub(b, a), t))
}
#[derive(Debug, Clone, Copy)]
pub struct Ray {
    pub o: V,
    pub d: V,
}
impl Ray {
    pub fn at(self, d: f64) -> V {
        add(self.o, scale(self.d, d))
    }
    pub fn range(self, p: V) -> f64 {
        dot(sub(p, self.o), self.d)
    }
    pub fn error(self, p: V) -> f64 {
        distance(p, self.at(self.range(p)))
    }
    pub fn closest(self, b: Self) -> Option<(V, f64)> {
        let c = dot(self.d, b.d);
        if c.abs() > 0.987 {
            return None;
        }
        let delta = sub(b.o, self.o);
        let t = (dot(delta, self.d) - c * dot(delta, b.d)) / (1. - c * c);
        let u = t * c - dot(delta, b.d);
        if !(0.25..15.).contains(&t) || !(0.25..15.).contains(&u) {
            return None;
        }
        let (p, q) = (self.at(t), b.at(u));
        Some((mix(p, q, 0.5), distance(p, q)))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Lens {
    pub width: u32,
    pub height: u32,
    pub fx: f64,
    pub fy: f64,
    pub cx: f64,
    pub cy: f64,
    pub distortion: [f64; 5],
    pub rotation: [V; 3],
    pub translation: V,
}
impl Lens {
    pub fn valid(&self) -> bool {
        let [a, b, c] = self.rotation;
        let cross = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        (64..=8192).contains(&self.width)
            && (64..=8192).contains(&self.height)
            && [self.fx, self.fy]
                .iter()
                .all(|&f| (0.12..6.).contains(&(f / self.width.max(self.height) as f64)))
            && (0.0..self.width as f64).contains(&self.cx)
            && (0.0..self.height as f64).contains(&self.cy)
            && norm(self.translation) < 40.
            && self.distortion.iter().all(|d| d.abs() < 25.)
            && [a, b, c].iter().all(|&r| (norm(r) - 1.).abs() < 0.001)
            && distance(cross, c) < 0.001
            && dot(a, b).abs() < 0.001
    }
    pub fn matches(&self, w: u32, h: u32) -> bool {
        w > 0
            && h > 0
            && ((w as f64 * self.height as f64) / (h as f64 * self.width as f64) - 1.).abs() < 0.012
    }
    pub fn to_world(&self, v: V) -> V {
        std::array::from_fn(|i| (0..3).map(|j| self.rotation[j][i] * v[j]).sum())
    }
    pub fn ray(&self, x: f64, y: f64) -> Option<Ray> {
        if !(0.0..=1.).contains(&x) || !(0.0..=1.).contains(&y) {
            return None;
        }
        let u = (x * self.width as f64 - self.cx) / self.fx;
        let v = (y * self.height as f64 - self.cy) / self.fy;
        let [k1, k2, p1, p2, k3] = self.distortion;
        let (mut a, mut b) = (u, v);
        for _ in 0..10 {
            let r = a * a + b * b;
            let f = 1. + r * (k1 + r * (k2 + r * k3));
            if !(0.25..4.).contains(&f) {
                return None;
            }
            let dx = 2. * p1 * a * b + p2 * (r + 2. * a * a);
            let dy = 2. * p2 * a * b + p1 * (r + 2. * b * b);
            let next = ((u - dx) / f, (v - dy) / f);
            let diff = (a - next.0).abs() + (b - next.1).abs();
            (a, b) = next;
            if diff < 1e-8 {
                break;
            }
        }
        let r = a * a + b * b;
        let radial = 1. + r * (k1 + r * (k2 + r * k3));
        if (a * radial + 2. * p1 * a * b + p2 * (r + 2. * a * a) - u)
            .hypot(b * radial + 2. * p2 * a * b + p1 * (r + 2. * b * b) - v)
            > 0.002
        {
            return None;
        }
        let d = self.to_world([a, b, 1.]);
        Some(Ray {
            o: self.to_world(scale(self.translation, -1.)),
            d: scale(d, 1. / norm(d)),
        })
    }
}
pub fn key(id: &str, p: &Profile) -> String {
    let input = format!("{id}\0{}\0{}x{}", p.lens, p.width, p.height);
    ring::digest::digest(&ring::digest::SHA256, input.as_bytes()).as_ref()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub fn laptop_profile() -> Profile {
    Profile {
        width: 1280,
        height: 720,
        lens: "directshow-30-fit-v1".into(),
    }
}

#[derive(Default, Clone, Deserialize, Serialize)]
pub struct Rig {
    pub version: u32,
    pub cameras: BTreeMap<String, Lens>,
    #[serde(default)]
    pub quality: serde_json::Value,
}
impl Rig {
    pub fn valid(&self) -> bool {
        self.version == 1
            && (2..=4).contains(&self.cameras.len())
            && self.cameras.values().all(Lens::valid)
    }
    pub fn load() -> Self {
        std::fs::read(crate::identity::home().join("room-v1.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .filter(Self::valid)
            .unwrap_or_default()
    }
}
