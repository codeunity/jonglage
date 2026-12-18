//! Joint-driven, shaded player meshes. Keep the reconstructed joints in their
//! original world coordinates. Missing extremities only affect this view.
use super::{Skeleton, Stage, Xyz};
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
fn cloth(rgb: [u8; 3]) -> Color32 {
    let [r, g, b] = rgb.map(|c| c.clamp(22, 236));
    Color32::from_rgb(r, g, b)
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
    labels: Vec<(Pos2, i64, bool)>,
}
impl Geometry<'_, '_> {
    fn shade(&self, color: Color32, normal: Xyz, faded: bool) -> Color32 {
        // Warm window light and a cool edge light help distinguish dark
        // clothing on the shaded side of the room and in profile.
        let key = dot(normal, [-0.51, 0.77, -0.38]).max(0.);
        let rim = (1. - dot(normal, self.view_dir).abs().min(1.)).powi(3);
        let value = 0.69 + key * 0.42;
        let [r, g, b, _] = color.to_array();
        let c = Color32::from_rgb(
            (value * r as f32 + key * 14. + rim * 8.) as u8,
            (value * g as f32 + key * 12. + rim * 12.) as u8,
            (value * b as f32 + key * 10. + rim * 18.) as u8,
        );
        if faded { c.gamma_multiply(0.46) } else { c }
    }

    fn ring(
        &mut self,
        prev: Option<&Ring>,
        color: Color32,
        faded: bool,
        vertex: impl Fn(f32, f32) -> (Xyz, Xyz),
    ) -> Ring {
        let base = self.mesh.vertices.len() as u32;
        let depth = CIRCLE.map(|(c, s)| {
            let (world, normal) = vertex(c, s);
            let (p, _, d) = self.stage.screen(world);
            self.mesh
                .colored_vertex(p, self.shade(color, normal, faded));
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
            (-0.045, 0., 0., seam, -1.),
            (-0.038, 0.179, 0.122, seam, -0.1),
            (0., 0.184, 0.124, color, 0.),
            (0.28, 0.168, 0.111, color, 0.),
            (0.76, 0.204, 0.137, color, 0.),
            (0.97, 0.209, 0.126, color, 0.22),
            (1.055, 0.173, 0.106, color, 0.55),
            (1.105, 0.088, 0.079, seam, 0.87),
            (1.10, 0., 0., seam, 1.),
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
        // The hairline rises on the face and wraps behind the ears. It
        // follows the shoulder axis when the viewer orbits the player.
        for (y, r, style) in [
            (-1., 0., SKIN),
            (-0.78, 0.57, SKIN),
            (-0.42, 0.86, SKIN),
            (0., 1., SKIN),
            (0.05, 1., HAIR),
            (0.62, 0.87, HAIR),
            (0.90, 0.54, HAIR),
            (1.05, 0., HAIR),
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
        let [x, _, z] = center;
        let base = self.mesh.vertices.len() as u32;
        let p = self.stage.screen([x, 0., z]).0;
        self.mesh
            .colored_vertex(p, Color32::from_black_alpha((alpha * 255.) as u8));
        for (c, s) in CIRCLE {
            let point = self.stage.screen([x + c * radius, 0., z + s * radius]).0;
            self.mesh.colored_vertex(point, Color32::TRANSPARENT);
        }
        for i in 0..12 {
            self.mesh
                .add_triangle(base, base + 1 + i, base + 1 + (i + 1) % 12);
        }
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
        let (Some(hips), Some(shoulders)) = (center(23, 0.106), center(11, 0.18)) else {
            return false;
        };
        let head = q(0).unwrap_or_else(|| offset(shoulders, UP, 0.24 * height));
        self.shadow(hips, 0.56 * build, if faded { 0.12 } else { 0.35 });
        self.shirt(hips, shoulders, right, build, top, faded);
        self.limb(
            offset(shoulders, UP, 0.02),
            head,
            [0.062 * limb, 0.054 * limb],
            SKIN,
            faded || q(0).is_none(),
        );
        let skull = offset(head, UP, 0.021);
        self.head(skull, right, height, faded || q(0).is_none());
        let pelvis = |i: usize| {
            q(23 + i).unwrap_or_else(|| {
                offset(
                    hips,
                    right,
                    if i == 0 {
                        -0.106 * build
                    } else {
                        0.106 * build
                    },
                )
            })
        };
        self.limb(pelvis(0), pelvis(1), [0.097 * limb; 2], pants, faded);
        for i in [0usize, 1] {
            let sign = if i == 0 { -1. } else { 1. };
            let shoulder =
                q(11 + i).unwrap_or_else(|| offset(shoulders, right, 0.18 * sign * build));
            let elbow = q(13 + i).unwrap_or_else(|| {
                q(15 + i).map_or_else(
                    || offset(between(shoulders, hips, 0.54), right, sign * 0.226 * build),
                    |w| between(shoulder, w, 0.5),
                )
            });
            let wrist = q(15 + i)
                .unwrap_or_else(|| offset(offset(elbow, UP, -0.23 * height), forward, 0.09));
            let faded_arm = faded || q(11 + i).is_none() || q(13 + i).is_none();
            let faded_wrist = faded || q(13 + i).is_none() || q(15 + i).is_none();
            if sleeves {
                self.limb(
                    shoulder,
                    elbow,
                    [0.078 * limb, 0.059 * limb],
                    top,
                    faded_arm,
                );
                self.limb(elbow, wrist, [0.063 * limb, 0.041 * limb], top, faded_wrist);
            } else {
                let cuff = between(shoulder, elbow, 0.48);
                self.limb(shoulder, cuff, [0.077 * limb, 0.066 * limb], top, faded_arm);
                self.limb(cuff, elbow, [0.052 * limb, 0.044 * limb], SKIN, faded_arm);
                self.limb(
                    elbow,
                    wrist,
                    [0.051 * limb, 0.033 * limb],
                    SKIN,
                    faded_wrist,
                );
            }
            self.limb(
                wrist,
                q(19 + i).unwrap_or_else(|| between(elbow, wrist, 1.26)),
                [0.041 * limb, 0.038 * limb],
                SKIN,
                faded || q(15 + i).is_none(),
            );

            let hip = pelvis(i);
            let toe = q(31 + i);
            let ankle =
                q(27 + i).or_else(|| toe.map(|p| offset(offset(p, forward, -0.13), UP, 0.035)));
            let knee = q(25 + i).unwrap_or_else(|| {
                ankle.map_or([hip[0], hip[1] * 0.52, hip[2]], |p| between(hip, p, 0.5))
            });
            let foot = ankle.unwrap_or([knee[0], (knee[1] - 0.43 * height).max(0.095), knee[2]]);
            let pose = Shoe::new(foot, toe, forward);
            let faded_thigh = faded || q(23 + i).is_none() || q(25 + i).is_none();
            let faded_shin = faded || q(25 + i).is_none() || q(27 + i).is_none();
            if long_pants {
                self.limb(hip, knee, [0.102 * limb, 0.072 * limb], pants, faded_thigh);
                self.limb(
                    knee,
                    pose.joint,
                    [0.075 * limb, 0.054 * limb],
                    pants,
                    faded_shin,
                );
            } else {
                let hem = between(hip, knee, 0.53);
                let calf = between(knee, pose.joint, 0.35);
                self.limb(hip, hem, [0.102 * limb, 0.084 * limb], pants, faded_thigh);
                self.limb(hem, knee, [0.069 * limb, 0.055 * limb], SKIN, faded_thigh);
                self.limb(knee, calf, [0.055 * limb, 0.062 * limb], SKIN, faded_shin);
                self.limb(
                    calf,
                    pose.joint,
                    [0.061 * limb, 0.036 * limb],
                    SKIN,
                    faded_shin,
                );
            }
            if pose.gap < 0.34 && ankle.is_some() && !faded {
                self.shadow(
                    between(pose.heel, pose.toe, 0.5),
                    0.18,
                    0.81 * (1. - pose.gap / 0.34),
                );
            }
            self.shoe(&pose, shoe, faded || toe.is_none() || q(27 + i).is_none());
        }
        let (p, scale, _) = self.stage.screen(skull);
        self.labels
            .push((p - vec2(0., 0.14 * scale + 14.), person.id, faded));
        true
    }

    fn finish(mut self) {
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
        let mut occupied = Vec::<Rect>::new();
        for (mut pt, id, faded) in self.labels {
            let text = id.to_string();
            let radius: f32 = if self.stage.rect.width() < 460. {
                8.5
            } else {
                10.5
            };
            let half = vec2(radius.max(4. + text.len() as f32 * 3.35), radius);
            let mut r = Rect::from_center_size(pt, half * 2.);
            if occupied.iter().any(|b| r.expand(1.).intersects(*b)) {
                pt.y -= 2. * radius + 2.;
                r = Rect::from_center_size(pt, half * 2.);
                if occupied.iter().any(|b| r.expand(1.).intersects(*b)) {
                    continue;
                }
            }
            if !self.stage.rect.contains_rect(r) {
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
}

pub(super) fn draw(stage: &Stage<'_>, players: &[Skeleton]) -> usize {
    if players.is_empty() {
        return 0;
    }
    let (sn, cs) = stage.view.yaw.sin_cos();
    let (rise, run) = stage.view.pitch.sin_cos();
    let mut scene = Geometry {
        stage,
        mesh: Mesh::default(),
        faces: Vec::new(),
        view_dir: [-sn * run, rise, -cs * run],
        labels: Vec::new(),
    };
    let count = players.iter().filter(|p| scene.player(p)).count();
    scene.finish();
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::{Orbit, RoomPose};
    use eframe::egui;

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
