//! Joint-driven, shaded player meshes. Corrections for missing or implausible
//! landmarks are applied only to the mesh, never to the tracking data.
use super::{Skeleton, Stage, Xyz, stage::viewport::Surface};
use eframe::egui::{Align2, Color32, FontId, Mesh, Pos2, Rect, Shape, Stroke, vec2};

const UP: Xyz = [0., 1., 0.];
const SKIN: Color32 = Color32::from_rgb(225, 181, 146);
const HAIR: Color32 = Color32::from_rgb(64, 49, 42);
const PALETTE: [Color32; 5] = [
    Color32::from_rgb(54, 149, 191),
    Color32::from_rgb(44, 166, 135),
    Color32::from_rgb(150, 120, 207),
    Color32::from_rgb(224, 103, 84),
    Color32::from_rgb(238, 183, 64),
];

fn offset(p: Xyz, dir: Xyz, d: f32) -> Xyz {
    std::array::from_fn(|i| p[i] + d * dir[i])
}
fn sub(a: Xyz, b: Xyz) -> Xyz {
    std::array::from_fn(|i| a[i] - b[i])
}
fn between(a: Xyz, b: Xyz, t: f32) -> Xyz {
    offset(a, sub(b, a), t)
}
fn dot(a: Xyz, b: Xyz) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross([x, y, z]: Xyz, [u, v, w]: Xyz) -> Xyz {
    [y * w - z * v, z * u - x * w, x * v - y * u]
}
fn unit(v: Xyz, fallback: Xyz) -> Xyz {
    let l = dot(v, v).sqrt();
    if l > 0.0001 {
        v.map(|a| a / l)
    } else {
        fallback
    }
}
// Cap only overextended segments, in metres. Preserve the observed bend,
// foreshortening and direction, including for a seated or leaning player.
fn within_reach(parent: Xyz, point: Xyz, maximum: f32) -> Xyz {
    let delta = sub(point, parent);
    let length2 = dot(delta, delta);
    if length2 > maximum * maximum {
        offset(parent, delta, maximum / length2.sqrt())
    } else {
        point
    }
}
// Fit a flexible two-bone chain between the observed end points. Only repair
// a broken segment, a missing hinge or a clearly backwards knee. A seated
// player's knee can legitimately be as high as their hip.
fn hinge(a: Xyz, measured: Option<Xyz>, b: Xyz, pole: Xyz, rest: [f32; 2], leg: bool) -> Xyz {
    let span = sub(b, a);
    let length = dot(span, span).sqrt();
    let axis = unit(span, [0., -1., 0.]);
    let project = |v| offset(v, axis, -dot(v, axis));
    let hint = project(pole);
    let fallback = unit(hint, unit(cross(axis, [1., 0., 0.]), UP));
    let mut direction = fallback;
    if let Some(mid) = measured {
        let upper = sub(mid, a);
        let lower = sub(mid, b);
        let side = project(upper);
        let reversed = leg && dot(side, hint) < -0.085;
        if !reversed {
            let plausible =
                |v, ideal: f32| (0.73 * ideal..=1.19 * ideal).contains(&dot(v, v).sqrt());
            if plausible(upper, rest[0]) && plausible(lower, rest[1]) {
                return mid;
            }
            if dot(side, side) > 0.0009 {
                direction = unit(side, fallback);
            }
        }
    }
    let [u, v] = rest;
    let along = ((length * length + u * u - v * v) / (2. * length.max(0.01))).clamp(0., length);
    let bend = (u * u - along * along).max(0.).sqrt().min(u * 0.91);
    offset(offset(a, axis, along), direction, bend)
}

// Each section is bound to the two neighbouring bones of a limb. Blend
// rotations around their shared pivot, normalizing the interpolated frame
// to preserve the radius at bent knees and elbows.
struct Skin {
    origin: Xyz,
    u: Xyz,
    v: Xyz,
    upper: Xyz,
    lower: Xyz,
    lengths: [f32; 2],
}
impl Skin {
    fn new([a, joint, b]: [Xyz; 3], right: Xyz) -> Self {
        let first = sub(joint, a);
        let last = sub(b, joint);
        let upper = unit(first, [0., -1., 0.]);
        let lower = unit(last, upper);
        let fallback = if upper[1].abs() < 0.9 {
            unit(cross(upper, UP), right)
        } else {
            right
        };
        let u = unit(cross(upper, lower), fallback);
        let v = unit(cross(upper, u), [0., 0., 1.]);
        Self {
            origin: joint,
            u: cross(v, upper),
            v,
            upper,
            lower,
            lengths: [dot(first, first).sqrt(), dot(last, last).sqrt()],
        }
    }
    fn section(&self, t: f32) -> (Xyz, Xyz, Xyz) {
        let s = ((t - 0.8) / 0.4).clamp(0., 1.);
        let w = s * s * (3. - 2. * s);
        let axis = unit(between(self.upper, self.lower, w), self.upper);
        let center = offset(
            self.origin,
            axis,
            (t - 1.) * self.lengths[usize::from(t >= 1.)],
        );
        (center, axis, unit(cross(axis, self.u), self.v))
    }
}
pub(super) fn cloth(rgb: [u8; 3]) -> Color32 {
    // Lift dark fabrics out of shadow without tinting every dark shirt
    // the same blue-grey. Preserve the differences between channels.
    let [r, g, b] = rgb;
    let lift = 66_u8.saturating_sub(r.max(g).max(b)) / 3;
    let [r, g, b] = rgb.map(|c| (c + lift).min(236));
    Color32::from_rgb(r, g, b)
}

// Shared by the painter and the GL fragment shader, in egui gamma space.
// The light rotates with the office, independently of the viewer's orbit.
pub(super) fn daylight(room_yaw: f32) -> [Xyz; 5] {
    let (s, c) = room_yaw.sin_cos();
    let [x, y, z] = unit([-0.68, 0.72, 0.15], UP);
    [
        [x * c + z * s, y, z * c - x * s],
        [0.755, 0.74, 0.73],   // ambient
        [0.075, 0.095, 0.115], // cool from above, warm from below
        [0.25, 0.24, 0.225],   // diffuse window light
        [0.054, 0.066, 0.079], // soft edge on dark fabrics
    ]
}

fn shade(color: Color32, normal: Xyz, view: Xyz, light: &[Xyz; 5]) -> Color32 {
    let [direction, ambient, sky, window, edge] = light;
    let diffuse = (0.5 + 0.5 * dot(normal, *direction)).powi(2);
    let rim = (1. - dot(normal, view).abs().min(1.)).powi(3);
    let channel = |i: usize| {
        let value = color[i] as f32;
        let light = ambient[i] + normal[1] * sky[i] + diffuse * window[i];
        let fill = edge[i] * (0.12 + 0.88 * diffuse + rim);
        (value * light + (255. - value) * fill).round() as u8
    };
    Color32::from_rgb(channel(0), channel(1), channel(2))
}

// The displayed shoe runs from heel to toe, with a fixed instep length.
// Keep planted soles level and allow either end to rise during a kick.
struct Shoe {
    joint: Xyz,
    heel: Xyz,
    toe: Xyz,
    gap: f32,
}
impl Shoe {
    fn new([x, y, z]: Xyz, toe: Option<Xyz>, forward: Xyz) -> Self {
        let [tx, ty, tz] = toe.unwrap_or_else(|| offset([x, y - 0.06, z], forward, 0.14));
        let swing = ((ty - 0.07) / 0.14).max((y - 0.21) / 0.10).clamp(0., 1.);
        let heel = (y - 0.044).max(0.058);
        let toe_y = (ty - 0.016 * (1. - swing))
            .clamp(heel - 0.14, heel + 0.14)
            .max(0.045);
        let heel_y = (toe_y + 0.013) * (1. - swing) + heel * swing;
        let delta = [tx - x, 0., tz - z];
        let weak = (0.11 - (tx - x).hypot(tz - z))
            .max((0.035 - dot(delta, forward)) * (1. - swing))
            .max(0.);
        let along = unit(offset(delta, forward, weak), forward);
        let span = (0.155_f32.powi(2) - (heel_y - toe_y).powi(2))
            .max(0.)
            .sqrt();
        Self {
            joint: [x, heel_y + 0.044, z],
            heel: offset([x, heel_y, z], along, -0.12 * span),
            toe: offset([x, toe_y, z], along, 0.88 * span),
            gap: (heel_y - 0.058).min(toe_y - 0.045).max(0.),
        }
    }
}

const A: f32 = 0.866_025_4;
const CIRCLE: [(f32, f32); 12] = [
    (1., 0.),
    (A, 0.5),
    (0.5, A),
    (0., 1.),
    (-0.5, A),
    (-A, 0.5),
    (-1., 0.),
    (-A, -0.5),
    (-0.5, -A),
    (0., -1.),
    (0.5, -A),
    (A, -0.5),
];
struct Ring {
    base: u32,
    depth: [f32; 12],
}
struct Geometry<'a, 'v> {
    stage: &'a Stage<'v>,
    mesh: Mesh,
    faces: Vec<(f32, [u32; 4])>,
    view_dir: Xyz,
    daylight: [Xyz; 5],
    labels: Labels,
    gpu: Option<&'a mut Surface>,
}
pub(super) type Labels = Vec<(Pos2, i64, bool)>;
impl Geometry<'_, '_> {
    fn ring(
        &mut self,
        prev: Option<&Ring>,
        color: Color32,
        faded: bool,
        vertex: impl Fn(f32, f32) -> (Xyz, Xyz),
    ) -> Ring {
        if let Some(gpu) = &mut self.gpu {
            let base = gpu.vertices.len() as u32;
            // Dim inferred limbs but keep cloth opaque. Alpha blending every
            // back face is what made a leaning player's clothes disappear.
            let ink = if faded {
                color.lerp_to_gamma(Color32::from_rgb(99, 114, 127), 0.38)
            } else {
                color
            };
            for (c, s) in CIRCLE {
                let (p, n) = vertex(c, s);
                gpu.push(p, n, ink);
            }
            if let Some(a) = prev {
                for i in 0..12 {
                    let j = (i + 1) % 12;
                    gpu.quad([a.base + i, a.base + j, base + j, base + i]);
                }
            }
            return Ring {
                base,
                depth: [0.; 12],
            };
        }
        let base = self.mesh.vertices.len() as u32;
        let depth = CIRCLE.map(|(c, s)| {
            let (world, normal) = vertex(c, s);
            let (p, _, d) = self.stage.screen(world);
            let ink = shade(color, normal, self.view_dir, &self.daylight);
            self.mesh
                .colored_vertex(p, if faded { ink.gamma_multiply(0.46) } else { ink });
            d
        });
        if let Some(a) = prev {
            for i in 0..12 {
                let j = (i + 1) % 12;
                let indices = [
                    a.base + i as u32,
                    a.base + j as u32,
                    base + j as u32,
                    base + i as u32,
                ];
                let [p, q, r, s] = indices.map(|k| self.mesh.vertices[k as usize].pos);
                let u = r - p;
                let v = s - q;
                // Winding in screen coordinates also handles a joint
                // pointing directly towards the viewer.
                if u.x * v.y - u.y * v.x > 0. {
                    self.faces.push((
                        (a.depth[i] + a.depth[j] + depth[i] + depth[j]) * 0.25,
                        indices,
                    ));
                }
            }
        }
        Ring { base, depth }
    }

    // Successive elliptical sections form tapered limbs with rounded ends.
    fn limb(&mut self, a: Xyz, b: Xyz, radii: [f32; 2], color: Color32, faded: bool) {
        let axis = unit(sub(b, a), UP);
        let horizontal = if axis[1].abs() > 0.9 {
            [1., 0., 0.]
        } else {
            UP
        };
        let u = unit(cross(horizontal, axis), [1., 0., 0.]);
        let v = cross(axis, u);
        let [r, t] = radii;
        let mut previous = None;
        for (center, radius, tilt) in [
            (offset(a, axis, -r * 0.92), 0., -1.),
            (offset(a, axis, -r * 0.63), r * 0.73, -0.66),
            (a, r, 0.),
            (b, t, 0.),
            (offset(b, axis, t * 0.63), t * 0.73, 0.66),
            (offset(b, axis, t * 0.92), 0., 1.),
        ] {
            previous = Some(self.ring(previous.as_ref(), color, faded, |c, s| {
                let radial = offset(u.map(|v| v * c), v, s);
                let normal = offset(
                    radial.map(|v| v * (1_f32 - tilt * tilt).max(0.).sqrt()),
                    axis,
                    tilt,
                );
                (offset(center, radial, radius), normal)
            }));
        }
    }

    fn skin(&mut self, rig: Skin, scale: f32, sections: &[(f32, f32, Color32)], faded: bool) {
        let mut previous = None;
        for (i, &(t, r, color)) in sections.iter().enumerate() {
            let (center, axis, v) = rig.section(t);
            let (t0, r0, _) = sections[i.saturating_sub(1)];
            let (t1, r1, _) = sections[(i + 1).min(sections.len() - 1)];
            let tilt = ((r0 - r1) * scale
                / ((t1 - t0) * rig.lengths[usize::from(t >= 1.)]).max(0.01))
            .clamp(-1.6, 1.6);
            previous = Some(self.ring(previous.as_ref(), color, faded, |c, s| {
                let radial = offset(rig.u.map(|n| n * c), v, s);
                let normal = unit(offset(radial, axis, tilt), axis);
                (offset(center, radial, r * scale), normal)
            }));
        }
    }

    fn shirt(
        &mut self,
        hips: Xyz,
        shoulders: Xyz,
        right: Xyz,
        build: f32,
        color: Color32,
        faded: bool,
    ) {
        let axis = unit(sub(shoulders, hips), UP);
        let v = unit(cross(axis, right), [0., 0., 1.]);
        let u = cross(v, axis);
        let seam = color.lerp_to_gamma(Color32::BLACK, 0.17);
        let mut prev = None;
        // A small overhang at the waist, a flared chest and a curved collar.
        for (t, w, r, ink, tilt) in [
            (-0.054, 0., 0., seam, -1.),
            (-0.05, 0.223, 0.149, seam, -0.1),
            (-0.026, 0.222, 0.149, color, 0.),
            (0.05, 0.215, 0.145, color, 0.),
            (0.18, 0.19, 0.122, color, 0.),
            (0.35, 0.173, 0.113, color, 0.),
            (0.76, 0.204, 0.137, color, 0.),
            (0.97, 0.209, 0.126, color, 0.22),
            (1.055, 0.185, 0.106, color, 0.55),
            (1.093, 0.106, 0.083, color, 0.78),
            (1.106, 0.09, 0.078, seam, 0.87),
            (1.120, 0.08, 0.070, seam, 0.94),
            (1.121, 0., 0., seam, 1.),
        ] {
            let center = between(hips, shoulders, t);
            prev = Some(self.ring(prev.as_ref(), ink, faded, |c, s| {
                let position = offset(offset(center, u, w * build * c), v, r * build * s);
                let normal = unit(
                    offset(offset(u.map(|n| n * c * 0.7), v, s), axis, tilt),
                    axis,
                );
                (position, normal)
            }));
        }
    }

    fn head(&mut self, center: Xyz, right: Xyz, scale: f32, faded: bool) {
        let rear = cross(UP, right);
        let mut prev = None;
        // The tracker measures no expression or gaze. Keep the face blank.
        let skin = SKIN;
        let hair = HAIR;
        for (y, r, style) in [
            (-1., 0., skin),
            (-0.78, 0.57, skin),
            (-0.42, 0.86, skin),
            (0., 1., skin),
            (0.05, 1., hair),
            (0.62, 0.87, hair),
            (0.90, 0.54, hair),
            (1.05, 0., hair),
        ] {
            prev = Some(self.ring(prev.as_ref(), style, faded, |c, s| {
                let level = y - s * 0.39 * (1_f32 - y * y).max(0.);
                let width = (1. - level * level).max(0_f32).sqrt().min(r);
                let local = offset(
                    offset(UP.map(|v| v * level * 1.22), right, c * width),
                    rear,
                    s * width * 1.07,
                );
                (offset(center, local, 0.105 * scale), unit(local, UP))
            }));
        }
    }

    fn shoe(&mut self, shoe: &Shoe, color: Color32, faded: bool) {
        let axis = unit(sub(shoe.toe, shoe.heel), [0., 0., -1.]);
        let u = unit(cross(UP, axis), [1., 0., 0.]);
        let v = cross(axis, u);
        let mut previous = None;
        for (t, w, r) in [
            (-0.31, 0., 0.),
            (-0.2, 0.048, 0.047),
            (0., 0.055, 0.058),
            (0.42, 0.059, 0.053),
            (0.96, 0.06, 0.044),
            (1.21, 0.045, 0.035),
            (1.30, 0., 0.),
        ] {
            let center = between(shoe.heel, shoe.toe, t);
            previous = Some(self.ring(previous.as_ref(), color, faded, |c, s| {
                let normal = offset(u.map(|a| a * c), v, s);
                (offset(offset(center, u, w * c), v, r * s), normal)
            }));
        }
    }

    fn shadow(&mut self, center: Xyz, radius: f32, alpha: f32) {
        if let Some(gpu) = &mut self.gpu {
            gpu.shadow(center, radius, radius * 0.8, alpha);
            return;
        }
        self.stage
            .contact(&mut self.mesh, center, radius, radius * 0.8, alpha);
    }

    fn player(&mut self, person: &Skeleton) -> bool {
        let q = |j: usize| {
            person
                .k
                .get(j)
                .copied()
                .flatten()
                .filter(|p| p.iter().all(|n| n.is_finite()))
        };
        let kit = person.appearance.as_ref();
        let skin = SKIN;
        let top = kit
            .and_then(|k| k.shirt)
            .map(cloth)
            .or(person.color)
            .unwrap_or(PALETTE[person.id.unsigned_abs() as usize % PALETTE.len()]);
        let pants = kit
            .and_then(|k| k.pants)
            .map(cloth)
            .unwrap_or(Color32::from_rgb(63, 80, 103));
        let shoe = kit
            .and_then(|k| k.shoes)
            .map(cloth)
            .unwrap_or(Color32::from_rgb(217, 227, 233));
        let height = kit
            .and_then(|k| k.height)
            .filter(|v| v.is_finite())
            .unwrap_or(1.)
            .clamp(0.9, 1.1) as f32;
        let build = kit
            .and_then(|k| k.build)
            .filter(|v| v.is_finite())
            .unwrap_or(1.)
            .clamp(0.82, 1.2) as f32;
        let limb = 0.38 + 0.62 * build;
        let long_pants = kit.is_some_and(|k| k.long_pants.unwrap_or(k.pants.is_some()));
        let sleeves = kit.is_some_and(|k| k.long_sleeves == Some(true));
        let faded = person.faded;

        // Borrow the other pair's heading to recover a missing shoulder or
        // hip, so the torso stays centred when one side becomes occluded.
        let pair = [11usize, 23].into_iter().find_map(|i| {
            let [x, _, z] = sub(q(i + 1)?, q(i)?);
            (x.hypot(z) > 0.04).then_some([x, 0., z])
        });
        let right = unit(pair.unwrap_or([-1., 0., 0.]), [-1., 0., 0.]);
        let forward = cross(right, UP);
        let center = |i: usize, r: f32| match (q(i), q(i + 1)) {
            (Some(a), Some(b)) => Some(between(a, b, 0.5)),
            (Some(p), _) | (_, Some(p)) => {
                let sign = if q(i).is_some() { 1. } else { -1. };
                Some(if pair.is_some() {
                    offset(p, right, sign * r * build)
                } else {
                    p
                })
            }
            _ => None,
        };
        let (Some(hips), Some(chest)) = (center(23, 0.106), center(11, 0.18)) else {
            return false;
        };
        let shoulders = within_reach(hips, chest, 0.64 * height);
        let spine = unit(sub(shoulders, hips), UP);
        let head = q(0).map_or_else(
            || offset(shoulders, spine, 0.193 * height),
            |p| {
                within_reach(
                    shoulders,
                    offset(p, forward, -0.078 * height),
                    0.20 * height,
                )
            },
        );
        self.shadow(hips, 0.52 * build, if faded { 0.055 } else { 0.16 });
        self.shirt(hips, shoulders, right, build, top, faded);
        self.limb(
            offset(shoulders, UP, 0.02),
            head,
            [0.062 * limb, 0.054 * limb],
            skin,
            faded || q(0).is_none(),
        );
        let skull = offset(head, UP, 0.012);
        self.head(skull, right, height * 1.045, faded || q(0).is_none());
        let pelvis = |i: usize| {
            let sign = if i == 0 { -1. } else { 1. };
            q(23 + i).map_or_else(
                || offset(hips, right, sign * 0.106 * build),
                |p| within_reach(hips, p, 0.15 * build),
            )
        };
        self.limb(pelvis(0), pelvis(1), [0.097 * limb; 2], pants, faded);
        for i in [0usize, 1] {
            let sign = if i == 0 { -1. } else { 1. };
            // The shirt has fixed cross sections. Even a very wide inferred
            // shoulder span must attach at its edge, including in profile.
            let shoulder = q(11 + i).map_or_else(
                || offset(shoulders, right, 0.18 * sign * build),
                |p| {
                    within_reach(
                        shoulders,
                        offset(shoulders, sub(p, chest), 1.),
                        0.18 * build,
                    )
                },
            );
            let shoulder = offset(shoulder, spine, -0.034 * height);
            let elbow = q(13 + i).unwrap_or_else(|| {
                q(15 + i).map_or_else(
                    || offset(between(shoulders, hips, 0.54), right, sign * 0.226 * build),
                    |w| between(shoulder, w, 0.5),
                )
            });
            let elbow = within_reach(shoulder, elbow, 0.38 * height);
            let wrist = q(15 + i)
                .unwrap_or_else(|| offset(offset(elbow, UP, -0.23 * height), forward, 0.09));
            let wrist = within_reach(elbow, wrist, 0.34 * height);
            let elbow = hinge(
                shoulder,
                q(13 + i),
                wrist,
                offset(forward.map(|n| -n), right, 0.28 * sign),
                [0.307 * height, 0.275 * height],
                false,
            );
            let arm = Skin::new([shoulder, elbow, wrist], right);
            let below = if sleeves { top } else { skin };
            let cuff = if sleeves {
                top
            } else {
                top.lerp_to_gamma(Color32::BLACK, 0.21)
            };
            self.skin(
                arm,
                limb,
                &[
                    (-0.22, 0., top),
                    (-0.15, 0.057, top),
                    (0., 0.077, top),
                    (0.28, 0.075, top),
                    (0.46, 0.068, top),
                    (0.48, 0.069, cuff),
                    (0.495, if sleeves { 0.067 } else { 0.054 }, below),
                    (0.75, if sleeves { 0.064 } else { 0.051 }, below),
                    (0.92, if sleeves { 0.058 } else { 0.043 }, below),
                    (1., if sleeves { 0.06 } else { 0.045 }, below),
                    (1.11, if sleeves { 0.061 } else { 0.047 }, below),
                    (1.31, if sleeves { 0.062 } else { 0.050 }, below),
                    (1.7, if sleeves { 0.048 } else { 0.038 }, below),
                    (1.94, if sleeves { 0.044 } else { 0.033 }, below),
                    (
                        1.97,
                        if sleeves { 0.044 } else { 0.033 },
                        below.lerp_to_gamma(Color32::BLACK, 0.14),
                    ),
                    (1.99, 0.033, skin),
                    (2., 0., skin),
                ],
                faded || q(13 + i).is_none(),
            );
            let fingers = q(19 + i).map_or_else(
                || between(elbow, wrist, 1.35),
                |p| within_reach(wrist, p, 0.141 * height),
            );
            self.limb(
                wrist,
                fingers,
                [0.037 * limb, 0.029 * limb],
                skin,
                faded || q(15 + i).is_none(),
            );
            self.limb(
                between(wrist, fingers, 0.28),
                offset(between(wrist, fingers, 0.62), forward, 0.043),
                [0.022 * limb, 0.014 * limb],
                skin,
                faded,
            );

            let hip = pelvis(i);
            let toe = q(31 + i);
            let ankle =
                q(27 + i).or_else(|| toe.map(|p| offset(offset(p, forward, -0.13), UP, 0.035)));
            let knee = q(25 + i).unwrap_or_else(|| {
                ankle.map_or([hip[0], hip[1] * 0.52, hip[2]], |p| between(hip, p, 0.5))
            });
            let knee = within_reach(hip, knee, 0.52 * height);
            let foot = ankle.unwrap_or([knee[0], (knee[1] - 0.43 * height).max(0.095), knee[2]]);
            let foot = within_reach(knee, foot, 0.52 * height);
            let pose = Shoe::new(foot, toe, forward);
            let knee = hinge(
                hip,
                q(25 + i),
                pose.joint,
                forward,
                [0.435 * height, 0.433 * height],
                true,
            );
            let leg = Skin::new([hip, knee, pose.joint], right);
            let hem = pants.lerp_to_gamma(Color32::BLACK, 0.17);
            let below = if long_pants { pants } else { skin };
            let sock = if long_pants {
                pants
            } else {
                shoe.lerp_to_gamma(Color32::WHITE, 0.27)
            };
            self.skin(
                leg,
                limb,
                &[
                    (-0.18, 0., pants),
                    (-0.1, 0.08, pants),
                    (0., 0.093, pants),
                    (0.26, 0.094, pants),
                    (0.54, 0.088, pants),
                    (0.56, 0.088, if long_pants { pants } else { hem }),
                    (0.57, if long_pants { 0.086 } else { 0.077 }, below),
                    (0.78, if long_pants { 0.077 } else { 0.063 }, below),
                    (0.93, if long_pants { 0.071 } else { 0.055 }, below),
                    (1., if long_pants { 0.073 } else { 0.056 }, below),
                    (1.12, if long_pants { 0.07 } else { 0.054 }, below),
                    (1.33, if long_pants { 0.076 } else { 0.061 }, below),
                    (1.68, if long_pants { 0.061 } else { 0.047 }, below),
                    (1.71, if long_pants { 0.061 } else { 0.05 }, sock),
                    (1.93, if long_pants { 0.055 } else { 0.038 }, sock),
                    (
                        1.96,
                        if long_pants { 0.055 } else { 0.038 },
                        sock.lerp_to_gamma(Color32::BLACK, 0.14),
                    ),
                    (2., 0.04, sock),
                    (2.04, 0., sock),
                ],
                faded || q(25 + i).is_none(),
            );
            if pose.gap < 0.34 && ankle.is_some() && !faded {
                self.shadow(
                    between(pose.heel, pose.toe, 0.5),
                    0.18,
                    0.44 * (1. - pose.gap / 0.34),
                );
            }
            self.shoe(&pose, shoe, faded || toe.is_none() || q(27 + i).is_none());
        }
        let (p, scale, _) = self.stage.screen(skull);
        self.labels
            .push((p - vec2(0., 0.14 * scale + 14.), person.id, faded));
        true
    }

    fn finish(mut self) -> Labels {
        // Paint all people in one depth order. A foot can cross in front
        // of a nearer torso during a pass between two tracked players.
        self.faces.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        self.mesh.indices.reserve(self.faces.len() * 6);
        for (_, [a, b, c, d]) in self.faces {
            self.mesh.add_triangle(a, b, c);
            self.mesh.add_triangle(a, c, d);
        }
        let p = &self.stage.painter;
        if !self.mesh.indices.is_empty() {
            p.add(Shape::mesh(self.mesh));
        }
        self.labels
    }
}

pub(super) fn labels(stage: &Stage<'_>, labels: Labels) {
    let p = &stage.painter;
    let mut occupied = Vec::<Rect>::new();
    for (mut pt, id, faded) in labels {
        let text = id.to_string();
        let radius: f32 = if stage.rect.width() < 460. { 8.5 } else { 10.5 };
        let half = vec2(radius.max(4. + text.len() as f32 * 3.35), radius);
        let mut r = Rect::from_center_size(pt, half * 2.);
        if occupied.iter().any(|b| r.expand(1.).intersects(*b)) {
            pt.y -= 2. * radius + 2.;
            r = Rect::from_center_size(pt, half * 2.);
            if occupied.iter().any(|b| r.expand(1.).intersects(*b)) {
                continue;
            }
        }
        if !stage.rect.contains_rect(r) {
            continue;
        }
        occupied.push(r);
        let fade = if faded { 0.56 } else { 1. };
        p.rect_filled(
            r,
            radius,
            Color32::from_rgb(16, 24, 32).gamma_multiply(fade),
        );
        p.rect_stroke(
            r,
            radius,
            Stroke::new(0.8_f32, Color32::WHITE.gamma_multiply(fade * 0.45)),
            eframe::egui::StrokeKind::Inside,
        );
        p.text(
            pt,
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(radius + 1.5),
            Color32::WHITE.gamma_multiply(fade),
        );
    }
}

pub(super) fn draw(stage: &Stage<'_>, players: &[Skeleton]) -> usize {
    let tags = assemble(stage, players, None);
    let count = tags.len();
    labels(stage, tags);
    count
}

pub(super) fn assemble(
    stage: &Stage<'_>,
    players: &[Skeleton],
    gpu: Option<&mut Surface>,
) -> Labels {
    if players.is_empty() {
        return vec![];
    }
    let (sn, cs) = stage.view.yaw.sin_cos();
    let (rise, run) = stage.view.pitch.sin_cos();
    let mut scene = Geometry {
        stage,
        mesh: Mesh::default(),
        faces: Vec::new(),
        view_dir: [-sn * run, rise, -cs * run],
        daylight: daylight(stage.room.yaw),
        labels: Vec::new(),
        gpu,
    };
    for player in players {
        scene.player(player);
    }
    scene.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::{Orbit, RoomPose};
    use eframe::egui;

    #[test]
    fn diffuse_light_follows_the_room_and_preserves_clothing_detail() {
        let light = daylight(0.);
        let key = light[0];
        let back = key.map(|v| -v);
        let dark = cloth([0; 3]);
        let shaded = shade(dark, back, back, &light);
        let lit = shade(dark, key, key, &light);
        for i in 0..3 {
            assert!(shaded[i] >= dark[i] / 2 && shaded[i] < lit[i]);
        }
        let rotated = daylight(std::f32::consts::FRAC_PI_2);
        let side = [key[2], key[1], -key[0]];
        assert_eq!(shade(dark, side, side, &rotated), lit);

        // Check the highlight and silhouette as well as an upturned shoulder.
        for normal in [key, UP, unit(offset(key, UP, 0.5), UP)] {
            for view in [normal, unit(cross(normal, [1., 0., 0.]), UP)] {
                for ink in [SKIN, cloth([255; 3])] {
                    let color = shade(ink, normal, view, &light);
                    assert!(color.r().max(color.g()).max(color.b()) < 255);
                }
            }
        }
    }

    #[test]
    fn dark_fabrics_keep_their_hue_in_older_recordings() {
        let neutral = cloth([10; 3]);
        assert_eq!(neutral.r(), neutral.g());
        assert_eq!(neutral.b(), neutral.g());
        let green = cloth([5, 28, 12]);
        assert_eq!(green.g() - green.r(), 23);
        assert_ne!(green, cloth([5, 12, 28]));
        assert_eq!(cloth([245, 251, 255]), Color32::from_gray(236));
    }

    #[test]
    fn seated_lean_is_preserved_and_outliers_stay_attached() {
        let hips = [0., 0.48, 3.];
        let shoulders = [0., 0.87, 3.33];
        let knee = [0.1, 0.49, 2.58];
        assert_eq!(within_reach(hips, shoulders, 0.64), shoulders);
        assert_eq!(within_reach(hips, knee, 0.52), knee);
        for limit in [0.15, 0.21, 0.33, 0.38, 0.52] {
            let joint = within_reach(shoulders, [2., 1.87, 5.33], limit);
            let d = sub(joint, shoulders);
            assert!((dot(d, d).sqrt() - limit).abs() < 0.00001);
            assert!((d[0] - 2. * d[1]).abs() < 0.00001);
            assert!((d[0] - d[2]).abs() < 0.00001);
        }
    }

    #[test]
    fn a_seated_knee_is_kept_and_a_missing_or_backwards_knee_folds_forward() {
        let hip = [0., 0.53, 3.];
        let ankle = [0., 0.102, 2.56];
        let knee = [0., 0.53, 2.56];
        let fit = |joint| hinge(hip, joint, ankle, [0., 0., -1.], [0.44, 0.428], true);
        assert_eq!(fit(Some(knee)), knee);
        for estimate in [fit(None), fit(Some([0., 0.1, 3.]))] {
            assert!((estimate[1] - knee[1]).abs() < 0.001);
            assert!((estimate[2] - knee[2]).abs() < 0.001);
        }
    }

    #[test]
    fn weighted_skin_preserves_radius_at_a_bent_elbow() {
        let elbow = [0., 1.1, 3.];
        let rig = Skin::new([[0., 1.4, 3.], elbow, [0., 1.1, 2.7]], [1., 0., 0.]);
        for t in [0.8, 0.95, 1., 1.05, 1.2] {
            let (position, axis, v) = rig.section(t);
            assert!((dot(v, v) - 1.).abs() < 1e-5);
            assert!(dot(v, rig.u).abs() < 1e-5);
            assert!(dot(v, axis).abs() < 1e-5);
            if t == 1. {
                assert_eq!(position, elbow);
                assert!((axis[1] - axis[2]).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn profile_and_overhead_views_handle_missing_joints() {
        let ctx = egui::Context::default();
        let mut player = Skeleton {
            id: 8,
            k: vec![None; 33],
            color: None,
            appearance: None,
            faded: false,
        };
        player.k[11] = Some([-0.16, 1.4, 3.55]);
        player.k[12] = Some([0.16, 1.4, 3.55]);
        player.k[23] = Some([-0.1, 0.93, 3.55]);
        player.k[31] = Some([-0.12, 0.06, 3.74]);
        for (yaw, pitch) in [(0., 0.12), (1.57, 0.31), (3., 1.56)] {
            let orbit = Orbit {
                yaw,
                pitch,
                zoom: 1.,
            };
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                let stage = Stage {
                    painter: ctx.layer_painter(egui::LayerId::background()),
                    rect: Rect::from_min_size(Pos2::ZERO, vec2(460., 360.)),
                    forest: None,
                    room: RoomPose::default(),
                    view: &orbit,
                };
                assert_eq!(draw(&stage, std::slice::from_ref(&player)), 1);
                let mut world = Surface::default();
                let labels = assemble(&stage, std::slice::from_ref(&player), Some(&mut world));
                assert_eq!(labels.len(), 1);
                assert!(world.indices.len() > 1000);
                assert!(
                    world
                        .indices
                        .iter()
                        .all(|&i| (i as usize) < world.vertices.len())
                );
                assert!(
                    world
                        .vertices
                        .iter()
                        .all(|v| v.position.iter().all(|c| c.is_finite()))
                );
            });
            let mesh = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Mesh(m) => Some(m),
                    _ => None,
                })
                .unwrap();
            assert!(mesh.is_valid() && mesh.indices.len() > 1000);
            assert!(mesh.vertices.iter().all(|v| v.pos.is_finite()));
        }
    }

    #[test]
    fn planted_and_airborne_shoes_keep_the_same_length() {
        let forward = [0., 0., -1.];
        let planted = Shoe::new([0., 0.08, 0.], Some([0., 0.02, -0.17]), forward);
        assert!(planted.gap < 0.001);
        assert!(planted.heel[1] >= 0.058 && planted.toe[1] >= 0.045);
        let kick = Shoe::new([0., 0.76, 0.], Some([0., 0.92, -0.3]), forward);
        assert!(kick.gap > 0.6 && kick.toe[1] > kick.heel[1]);
        for shoe in [planted, kick, Shoe::new([0., 0.1, 0.], None, forward)] {
            let delta = sub(shoe.toe, shoe.heel);
            assert!((dot(delta, delta).sqrt() - 0.155).abs() < 0.0001);
        }
    }
}
