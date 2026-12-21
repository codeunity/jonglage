//! Cutaway office in the plan's local metres. The room transform only moves
//! scenery. Ball tracks and skeletons stay in their measured coordinates.
use super::{RoomPose, Stage, Xyz, stage::viewport::Surface};
use eframe::egui::{Color32, Id, Mesh, Pos2, Rect, Shape, TextureId, epaint::Vertex, pos2};
use std::f32::consts::TAU;
use std::sync::Arc;

const LEFT: f32 = -6.45;
const RIGHT: f32 = 3.05;
const FRONT: f32 = -12.27;
const BACK: f32 = 6.58;
const GLASS: f32 = 1.205;
const HIGH: f32 = 3.;
const IVORY: [u32; 3] = [0xd4cbbc, 0xf4f0e7, 0xe9e5dc];
const COOL: [u32; 3] = [0xb7bdbf, 0xe3e7e7, 0xd5dcdf];
pub(super) const CONTACT: Color32 = Color32::from_rgb(0x30, 0x18, 0x08);

#[derive(Clone, PartialEq)]
struct Key {
    rect: Rect,
    orbit: Xyz,
    room: RoomPose,
    forest: Option<TextureId>,
}

// Shapes hold reference counted meshes. Keep the two most recent projections
// so opening the large viewer above the live panel does not thrash the cache.
#[derive(Clone, Default)]
struct Cache(Vec<(Key, Vec<Shape>)>);

pub(super) fn draw(stage: &Stage<'_>) {
    let key = Key {
        rect: stage.rect,
        orbit: [stage.view.yaw, stage.view.pitch, stage.view.zoom],
        room: stage.room,
        forest: stage.forest,
    };
    let id = Id::new("office-mesh");
    let ctx = stage.painter.ctx();
    let mut cache = ctx.data(|d| d.get_temp::<Cache>(id)).unwrap_or_default();
    if let Some((_, shapes)) = cache.0.iter().find(|(k, _)| *k == key) {
        stage.painter.extend(shapes.iter().cloned());
        return;
    }
    let mut room = Room {
        stage,
        eye: stage.room_eye(),
        mesh: Mesh::default(),
        layers: Vec::new(),
        gpu: None,
    };
    room.build();
    room.flush();
    stage.painter.extend(room.layers.iter().cloned());
    cache.0.insert(0, (key, room.layers));
    cache.0.truncate(2);
    ctx.data_mut(|d| d.insert_temp(id, cache));
}

// Keep the room in world space. Only camera orbit / zoom / alignment can
// change which walls are cut away and how wide the thin details should be.
#[derive(Clone)]
struct StaticRoom(Key, bool, Arc<Surface>);

pub(super) fn surface(stage: &Stage<'_>, show_room: bool) -> Arc<Surface> {
    let key = Key {
        rect: Rect::from_min_size(Pos2::ZERO, stage.rect.size()),
        orbit: [stage.view.yaw, stage.view.pitch, stage.view.zoom],
        room: stage.room,
        forest: stage.forest,
    };
    let ctx = stage.painter.ctx();
    let id = Id::new("office-3d");
    if let Some(StaticRoom(old, shown, mesh)) = ctx.data(|d| d.get_temp::<StaticRoom>(id))
        && old == key
        && shown == show_room
    {
        return mesh;
    }
    let mut surface = Surface::default();
    if show_room {
        let mut room = Room {
            stage,
            eye: stage.room_eye(),
            mesh: Mesh::default(),
            layers: Vec::new(),
            gpu: Some(&mut surface),
        };
        room.build();
    } else {
        let eye = stage.eye();
        let grid = Color32::from_rgb(37, 61, 75);
        for i in -6..=6 {
            surface.line(eye, [i as f32, 0., 0.], [i as f32, 0., 10.], 0.01, grid);
        }
        for i in 0..=10 {
            surface.line(eye, [-6., 0., i as f32], [6., 0., i as f32], 0.01, grid);
        }
    }
    surface.sort_layers();
    let mesh = Arc::new(surface);
    ctx.data_mut(|d| d.insert_temp(id, StaticRoom(key, show_room, mesh.clone())));
    mesh
}

struct Room<'a, 'v> {
    stage: &'a Stage<'v>,
    eye: Xyz,
    mesh: Mesh,
    layers: Vec<Shape>,
    gpu: Option<&'a mut Surface>,
}

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0., 1.))
}
fn noise(seed: &mut u32) -> f32 {
    *seed = (*seed as u64 * 16807 % 2147483647) as u32;
    *seed as f32 / 2147483647.
}

impl Room<'_, '_> {
    fn flush(&mut self) {
        if !self.mesh.is_empty() {
            self.layers
                .push(Shape::mesh(std::mem::take(&mut self.mesh)));
        }
    }
    fn at(&self, p: Xyz) -> Xyz {
        self.stage.room_point(p)
    }
    fn quad(&mut self, pts: [Xyz; 4], colors: [Color32; 4]) {
        if let Some(gpu) = &mut self.gpu {
            gpu.panel(pts, colors);
        } else {
            self.flat(pts.map(|p| self.stage.screen(p).0), colors);
        }
    }
    fn flat(&mut self, pts: [Pos2; 4], colors: [Color32; 4]) {
        if !Rect::from_points(&pts).intersects(self.stage.rect) {
            return;
        }
        let n = self.mesh.vertices.len() as u32;
        for (pt, c) in pts.into_iter().zip(colors) {
            self.mesh.colored_vertex(pt, c);
        }
        self.mesh.add_triangle(n, n + 1, n + 2);
        self.mesh.add_triangle(n, n + 2, n + 3);
    }

    fn line(&mut self, a: Xyz, b: Xyz, color: Color32, width: f32) {
        if let Some(gpu) = &mut self.gpu {
            let stage = self.stage;
            gpu.line(
                stage.eye(),
                stage.room_point(a),
                stage.room_point(b),
                width / stage.room.scale,
                color,
            );
            return;
        }
        let (p, u, _) = self.stage.screen(self.stage.room_point(a));
        let (q, v, _) = self.stage.screen(self.stage.room_point(b));
        let d = q - p;
        if d.length_sq() < 0.01 {
            return;
        }
        let pixels = width * 0.5 * (u + v) / self.stage.room.scale;
        let normal = d.normalized().rot90() * pixels.max(0.7) * 0.5;
        let c = color.gamma_multiply((pixels / 0.7).min(1.));
        self.flat([p + normal, p - normal, q - normal, q + normal], [c; 4]);
    }

    fn panel(&mut self, [x, z, u, v]: [f32; 4], [lo, hi]: [f32; 2], bottom: Color32, top: Color32) {
        self.quad(
            [[x, lo, z], [x, hi, z], [u, hi, v], [u, lo, v]].map(|p| self.at(p)),
            [bottom, top, top, bottom],
        );
    }
    fn gradient(&mut self, span: [f32; 4], [lo, hi]: [f32; 2], colors: [u32; 3]) {
        let [a, b, c] = colors.map(rgb);
        let mid = lo + (hi - lo) * 0.53;
        self.panel(span, [lo, mid], a, b);
        self.panel(span, [mid, hi], b, c);
    }
    fn top(&mut self, [x, z, u, v]: [f32; 4], y: f32, c: u32) {
        self.quad(
            [[x, y, z], [u, y, z], [u, y, v], [x, y, v]].map(|p| self.at(p)),
            [rgb(c); 4],
        );
    }
    fn block(&mut self, base: [f32; 4], levels: [f32; 2], colors: [u32; 3]) {
        let [x, z, u, v] = base;
        let [ex, ey, ez] = self.eye;
        if ez < z || ez > v {
            let end = if ez < z { z } else { v };
            let c = rgb(colors[0]);
            self.panel([x, end, u, end], levels, mix(c, Color32::BLACK, 0.08), c);
        }
        if ex < x || ex > u {
            let end = if ex < x { x } else { u };
            let c = rgb(colors[1]);
            self.panel([end, z, end, v], levels, mix(c, Color32::BLACK, 0.07), c);
        }
        if ey > levels[1] {
            self.top(base, levels[1], colors[2]);
        }
    }
    fn ellipse(&mut self, center: Xyz, a: Xyz, b: Xyz, colors: [Color32; 2]) {
        if let Some(gpu) = &mut self.gpu {
            let n = gpu.push(center, [0.; 3], colors[0]);
            for i in 0..24 {
                let (s, c) = (i as f32 * TAU / 24.).sin_cos();
                let p = std::array::from_fn(|j| {
                    center[j] + c * (a[j] - center[j]) + s * (b[j] - center[j])
                });
                gpu.push(p, [0.; 3], colors[1]);
                gpu.indices
                    .extend_from_slice(&[n, n + 1 + i, n + 1 + (i + 1) % 24]);
            }
            return;
        }
        let [center, a, b] = [center, a, b].map(|p| self.stage.screen(p).0);
        let n = self.mesh.vertices.len() as u32;
        self.mesh.colored_vertex(center, colors[0]);
        for i in 0..=24 {
            let (s, c) = (i as f32 * TAU / 24.).sin_cos();
            self.mesh
                .colored_vertex(center + (a - center) * c + (b - center) * s, colors[1]);
            if i > 0 {
                self.mesh.add_triangle(n, n + i, n + i + 1);
            }
        }
    }
    fn shadow(&mut self, x: f32, z: f32, rx: f32, rz: f32, strength: f32) {
        self.ellipse(
            self.at([x, 0.001, z]),
            self.at([x + rx, 0.001, z]),
            self.at([x, 0.001, z + rz]),
            [CONTACT.gamma_multiply(strength), Color32::TRANSPARENT],
        );
    }

    // Split at each return in the floor plan. These strips give the same
    // footprint as the web renderer's clipping path, even from directly above.
    fn floor(&mut self, start: f32, end: f32) {
        let mut seed = 1217;
        for (l, r, limit) in [(LEFT, -3.9, 1.43), (-3.9, 0., 0.), (0., RIGHT, BACK)] {
            let mut x = l;
            while x < r {
                let u = (x + 0.155).min(r);
                let mut z = FRONT;
                while z < BACK {
                    let v = (z + if z == FRONT { 0.10 } else { 0.86 } + noise(&mut seed) * 1.04)
                        .min(BACK);
                    let variation = noise(&mut seed);
                    let grain = x + (u - x) * noise(&mut seed);
                    let lo = z.max(start);
                    let hi = v.min(limit).min(end);
                    if hi > lo {
                        let color = |x: f32, z: f32| {
                            let mut c = if z < 0. {
                                mix(rgb(0x956e51), rgb(0xe3b179), (z + 8.) / 8.)
                            } else {
                                mix(rgb(0xe3b179), rgb(0xa9825d), z / BACK)
                            };
                            let glow = (1. - (x - 1.35).hypot(z - 0.8) / 5.2).max(0.);
                            c = mix(c, rgb(0xfff9e8), glow * 0.42);
                            // Broad, slanted pools of daylight below the actual
                            // windows. Bake the shading once into each plank.
                            let window = (z + (RIGHT - x) * 0.46 + 2.8).abs();
                            let spill = ((2.5 - window) * 0.48).clamp(0., 1.)
                                * ((x + 2.55) / 5.6).clamp(0., 1.);
                            c = mix(c, rgb(0xfff5df), 0.25 * spill);
                            let wall = if limit == 0. { (-z / 0.42).min(1.) } else { 1. };
                            let edge = wall.min((RIGHT - x) / 0.5).min((x - LEFT) / 0.5);
                            c = mix(c, rgb(0x492608), 0.26 * (1. - edge));
                            mix(
                                c,
                                if variation < 0.5 {
                                    rgb(0x643a17)
                                } else {
                                    rgb(0xffedc4)
                                },
                                0.15 * (variation - 0.5).abs(),
                            )
                        };
                        let pts = [[x, 0., lo], [u, 0., lo], [u, 0., hi], [x, 0., hi]];
                        self.quad(pts.map(|a| self.at(a)), pts.map(|[x, _, z]| color(x, z)));
                        let seam = rgb(0x542909).gamma_multiply(0.18);
                        self.line([x, 0., lo], [x, 0., hi], seam, 0.009);
                        self.line(
                            [grain, 0., lo],
                            [grain, 0., hi],
                            seam.gamma_multiply(0.38),
                            0.012,
                        );
                        self.line([x, 0., hi], [u, 0., hi], seam, 0.008);
                    }
                    z = v;
                }
                x = u;
            }
        }
    }

    fn wall(&mut self, span: [f32; 4], colors: [u32; 3]) {
        self.gradient(span, [0.065, HIGH], colors);
        self.panel(span, [0., 0.065], rgb(0xe8e5de), rgb(0xfffef9));
        let [x, z, u, v] = span;
        self.line([x, HIGH, z], [u, HIGH, v], rgb(0xfffdf3), 0.045);
    }
    fn windows(&mut self, x: f32, z: f32, v: f32) {
        let x = x - x.signum() * 0.018;
        let span = [x, z, x, v];
        self.gradient(span, [0.90, 2.4], [0xd3e2e7, 0xfbffff, 0xc0d6df]);
        let frame = rgb(0xfffef9);
        for i in 0..=4 {
            let zi = z + (v - z) * i as f32 / 4.;
            self.line([x, 0.9, zi], [x, 2.4, zi], frame, 0.045);
        }
        for i in 0..=8 {
            let y = 1.96 + i as f32 * 0.055;
            self.line(
                [x, y, z],
                [x, y, v],
                rgb(0x8e9ba8).gamma_multiply(0.7),
                0.022,
            );
        }
        self.line([x, 0.90, z], [x, 0.90, v], frame, 0.045);
    }

    fn walls(&mut self, start: f32, end: f32) {
        let [ex, _, ez] = self.eye;
        if ez < GLASS {
            self.wall([0., BACK, RIGHT, BACK], [0xc7c5bd, 0xfcfdfc, 0xd2dfe5]);
            if ex > 0. {
                self.wall([0., GLASS, 0., BACK], COOL);
            }
            self.wall([LEFT, 1.43, -3.9, 1.43], COOL);
            self.gradient(
                [LEFT + 0.18, 1.43, LEFT + 1.23, 1.43],
                [0., 2.4],
                [0xb1bfc1, 0xfafcf4, 0xdbeaf2],
            );
            if ex < -3.9 {
                self.wall([-3.9, 0., -3.9, 1.43], IVORY);
            }
        }
        if ex > LEFT {
            self.wall([LEFT, start, LEFT, 1.43], COOL);
            for (a, b) in [(-12.22, -7.92), (-7.47, -3.47), (-3.02, -0.37)] {
                if a >= start {
                    self.windows(LEFT, a, b);
                }
            }
        }
        if ex < RIGHT {
            self.wall([RIGHT, start, RIGHT, end], IVORY);
            for (a, b) in [(-12.22, -7.92), (-7.47, -3.47), (1.43, 5.58)] {
                if a >= start && b <= end {
                    self.windows(RIGHT, a, b);
                }
            }
            // Framed geometric print opposite the lounge divider.
            for (z, v, y, h, c, inset) in [
                (-3.23, -2.39, 1.09, 2.16, 0x282a2c, 0.021),
                (-3.20, -2.42, 1.12, 2.13, 0xfaf5e8, 0.023),
                (-3.10, -2.52, 1.29, 1.99, 0x4a5056, 0.025),
            ] {
                self.panel([RIGHT - inset, z, RIGHT - inset, v], [y, h], rgb(c), rgb(c));
            }
            let a = self.at([RIGHT - 0.027, 1.29, -3.1]);
            self.quad(
                [
                    a,
                    self.at([RIGHT - 0.027, 1.65, -2.52]),
                    self.at([RIGHT - 0.027, 1.29, -2.52]),
                    a,
                ],
                [rgb(0xbf493b); 4],
            );
            self.panel(
                [RIGHT - 0.029, -2.87, RIGHT - 0.029, -2.70],
                [1.49, 1.82],
                rgb(0xe1c4a0),
                rgb(0xe1c4a0),
            );
        }
        if ez > -7.52 {
            self.wall([LEFT, FRONT, RIGHT, FRONT], [0x916e57, 0xbd9877, 0xb28d70]);
            for i in 0..68 {
                let x = LEFT + i as f32 * 0.14;
                self.line(
                    [x, 0., FRONT],
                    [x, HIGH, FRONT],
                    rgb(0x53301c).gamma_multiply(0.14),
                    0.012,
                );
            }
        }
    }

    fn clock_wall(&mut self) {
        self.wall([-3.9, 0., 0., 0.], IVORY);
        self.panel(
            [-3.9, -0.01, 0., -0.01],
            [2.55, HIGH],
            rgb(0xedeae1),
            rgb(0xf9f7ee),
        );
        self.panel(
            [-3.9, -0.01, 0., -0.01],
            [2.43, 2.55],
            Color32::TRANSPARENT,
            rgb(0x65533d).gamma_multiply(0.19),
        );
        self.panel(
            [-2.835, -0.02, -1.335, -0.02],
            [0.94, 1.97],
            rgb(0x172736),
            rgb(0x243b51),
        );
        if let Some(texture) = self.stage.forest {
            let corners = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(x, y)| {
                (
                    self.at([-2.81 + 1.45 * x, 1.94 - 0.97 * y, -0.023]),
                    pos2(x * 0.844, y),
                )
            });
            if let Some(gpu) = &mut self.gpu {
                let ids = corners.map(|(p, uv)| {
                    let index = gpu.push(p, [0.; 3], Color32::WHITE);
                    gpu.vertices[index as usize].uv = [uv.x, uv.y];
                    index
                });
                gpu.quad(ids);
            } else {
                self.flush();
                let mut print = Mesh::with_texture(texture);
                for (p, uv) in corners {
                    print.vertices.push(Vertex {
                        pos: self.stage.screen(p).0,
                        uv,
                        color: Color32::WHITE,
                    });
                }
                print.add_triangle(0, 1, 2);
                print.add_triangle(0, 2, 3);
                self.layers.push(Shape::mesh(print));
            }
        }
        self.block(
            [-2.102, -0.252, -1.298, 0.],
            [2.202, 2.50],
            [0xfffdf3, 0xd1cbc0, 0xfffef7],
        );
        self.line(
            [-2.05, 2.23, -0.252],
            [-1.35, 2.23, -0.252],
            rgb(0x98948d),
            0.025,
        );
        for (r, c, z) in [(0.166, 0x808384, -0.032), (0.150, 0xf5f2e9, -0.036)] {
            let at = |x: f32, y: f32| [-0.53 + x, 1.99 + y, z];
            self.ellipse(
                self.at(at(0., 0.)),
                self.at(at(r, 0.)),
                self.at(at(0., r)),
                [rgb(c); 2],
            );
        }
        let at = |x, y| [-0.53 + x, 1.99 + y, -0.052];
        for i in 0..12 {
            let (s, c) = (i as f32 * TAU / 12.).sin_cos();
            self.line(
                at(s * 0.122, c * 0.122),
                at(s * 0.138, c * 0.138),
                rgb(0x66696c),
                0.01,
            );
        }
        for (x, y) in [(-0.072, 0.042), (0.045, 0.102)] {
            self.line(at(0., 0.), at(x, y), rgb(0x383c40), 0.014);
        }
        for y in [0.93, 1.01, 1.09, 1.17] {
            self.panel(
                [-0.19, -0.013, -0.11, -0.013],
                [y, y + 0.067],
                rgb(0xbab9af),
                rgb(0xfffef6),
            );
        }
        self.block(
            [-3., -0.31, -2.56, 0.],
            [0., 0.24],
            [0x33312a, 0x1d2222, 0x48473b],
        );
    }

    fn plant(&mut self, x: f32, z: f32, h: f32) {
        self.shadow(x, z, 0.44, 0.38, 0.34);
        self.block(
            [x - 0.17, z - 0.17, x + 0.17, z + 0.17],
            [0., 0.39],
            [0x343b37, 0x1f292b, 0x48483f],
        );
        let mut seed = 386;
        for i in 0..24 {
            let (s, c) = (i as f32 * 2.4).sin_cos();
            let r = 0.14 + noise(&mut seed) * 0.23;
            let y = h * (0.51 + noise(&mut seed) * 0.45);
            let ink = rgb([0x294c39, 0x68844a, 0x356044, 0x456c43][i % 4]);
            let pt = |t: f32, w: f32| {
                let arm = r * t * (0.64 + 0.36 * t);
                let rise = 0.35 * (1. - t) * (1. - t) + 2. * t * (1. - t) * (y + 0.18) + y * t * t;
                [
                    x + c * arm + s * w,
                    rise - w.abs() * 0.36,
                    z + s * arm - c * w,
                ]
            };
            for j in 0..5 {
                let band = |n: f32| {
                    let t = n / 5.;
                    let w = 0.055 * (t * TAU * 0.5).sin();
                    [pt(t, w), pt(t, 0.), pt(t, -w)]
                };
                let [a, b, c] = band(j as f32);
                let [d, e, f] = band((j + 1) as f32);
                let l = mix(ink, rgb(0xecffc0), 0.14);
                self.quad([a, b, e, d].map(|p| self.at(p)), [ink, l, l, ink]);
                self.quad([b, c, f, e].map(|p| self.at(p)), [l, ink, ink, l]);
            }
        }
    }

    fn dining(&mut self, overhead: bool) {
        self.shadow(1.6, 4.83, 1.32, 2.1, 0.26);
        let near = if self.eye[0] > 1.6 { 1. } else { -1. };
        for side in [-near, near] {
            if side == near {
                for x in [1.15, 2.05] {
                    for z in [3.33 + 0.05, 6.33 - 0.05] {
                        self.line([x, 0., z], [x, 0.75, z], rgb(0xb2b4af), 0.045);
                    }
                }
                self.block(
                    [1.1, 3.33, 2.1, 6.33],
                    [0.704, 0.75],
                    [0xdedace, 0xb6c4c8, 0xf7f5eb],
                );
            }
            let x = 1.6 + side * 0.72;
            for (z, c) in [
                (5.96, 0xcb5135),
                (5.21, 0xe17d38),
                (4.46, 0xcc4333),
                (3.71, if side > 0. { 0xf3c728 } else { 0xdc5034 }),
            ] {
                for s in [-1., 1.] {
                    for t in [-1., 1.] {
                        self.line(
                            [x + 0.19 * s, 0., z + 0.19 * t],
                            [x + 0.1 * s, 0.45, z + 0.12 * t],
                            rgb(0x464343),
                            0.018,
                        );
                    }
                }
                self.block(
                    [x - 0.21, z - 0.2, x + 0.21, z + 0.2],
                    [0.42, 0.465],
                    [c; 3],
                );
                let edge = x + 0.2 * side;
                self.panel(
                    [edge, z - 0.2, edge, z + 0.2],
                    [0.45, 0.86],
                    mix(rgb(c), Color32::BLACK, 0.27),
                    rgb(c),
                );
            }
        }
        if !overhead {
            for (x, u) in [(0., 0.6), (1.7, RIGHT)] {
                self.panel(
                    [x, GLASS, u, GLASS],
                    [0., HIGH],
                    rgb(0xcae6ef).gamma_multiply(0.09),
                    rgb(0xecfcff).gamma_multiply(0.44),
                );
                self.panel(
                    [x, GLASS, u, GLASS],
                    [0.88, 1.78],
                    rgb(0xb6cdd6).gamma_multiply(0.73),
                    rgb(0xe4f0f3).gamma_multiply(0.76),
                );
                for edge in [x, u] {
                    self.line(
                        [edge, 0., GLASS],
                        [edge, HIGH, GLASS],
                        rgb(0x677580).gamma_multiply(0.65),
                        0.017,
                    );
                }
                self.quad(
                    [
                        [x, 0.06, GLASS],
                        [x + 0.08, 0.06, GLASS],
                        [x + 0.55, HIGH, GLASS],
                        [x + 0.47, HIGH, GLASS],
                    ]
                    .map(|p| self.at(p)),
                    [Color32::WHITE.gamma_multiply(0.23); 4],
                );
            }
            self.line(
                [0., HIGH, GLASS],
                [RIGHT, HIGH, GLASS],
                rgb(0x637078),
                0.036,
            );
            self.line(
                [1.75, 0.81, GLASS],
                [1.75, 1.29, GLASS],
                rgb(0x717a7b),
                0.028,
            );
        }
    }

    fn chair(&mut self, x: f32, z: f32, side: f32) {
        self.shadow(x, z, 0.46, 0.39, 0.25);
        for s in [-1., 1.] {
            for t in [-1., 1.] {
                self.line(
                    [x, 0.12, z],
                    [x + 0.21 * s, 0.04, z + t * 0.21],
                    rgb(0x393a3b),
                    0.038,
                );
            }
        }
        self.line([x, 0.07, z], [x, 0.49, z], rgb(0x2d3237), 0.055);
        self.block(
            [x - 0.22, z - 0.24, x + 0.22, z + 0.24],
            [0.42, 0.49],
            [0x272b30, 0x1f2429, 0x3a4146],
        );
        let rest = z + 0.23 * side;
        self.block(
            [x - 0.20, rest - 0.04, x + 0.20, rest + 0.04],
            [0.48, 1.02],
            [0x373f45, 0x212426, 0x51565b],
        );
    }

    fn desk(&mut self, x: f32, join: f32, width: f32, side: f32) {
        let z = join + side * 0.45;
        let end = join + side * 1.17;
        let near = (self.eye[2] - z) * side > 0.;
        self.shadow(x, z, width * 0.65, 0.74, 0.27);
        if !near {
            self.chair(x, end, side);
        }
        for s in [-1., 1.] {
            for t in [-1., 1.] {
                let px = x + s * (width * 0.5 - 0.16);
                self.line(
                    [px, 0., z + t * 0.36],
                    [px, 0.67, z + t * 0.36],
                    rgb(0x383736),
                    0.033,
                );
            }
        }
        self.block(
            [x - width * 0.5, z - 0.45, x + width * 0.5, z + 0.45],
            [0.65, 0.685],
            [0x595456, 0x4d4743, 0x625e5e],
        );
        let screen = join + side * 0.19;
        self.line([x, 0.68, screen], [x, 0.99, screen], rgb(0x272c31), 0.055);
        self.block(
            [x - 0.42, screen - 0.03, x + 0.42, screen + 0.03],
            [0.8, 1.3],
            [0x22262d, 0x292f37, 0x424b53],
        );
        if (self.eye[2] - screen) * side > 0. {
            let at = screen + side * 0.031;
            self.gradient(
                [x - 0.39, at, x + 0.39, at],
                [0.83, 1.27],
                [0x1f3450, 0x426b93, 0x131f31],
            );
        }
        self.top([x - 0.25, z - 0.065, x + 0.25, z + 0.065], 0.687, 0x24272d);
        if near {
            self.chair(x, end, side);
        }
    }

    fn workstations(&mut self, overhead: bool) {
        let [ex, _, ez] = self.eye;
        if ez > -7.52 || overhead {
            for x in [-4.54, -3.66] {
                for z in [-12.2, -9.32] {
                    self.line([x, 0., z], [x, 0.74, z], rgb(0xa6a7a4), 0.05);
                }
            }
            self.block(
                [-4.6, -12.26, -3.6, -9.26],
                [0.71, 0.75],
                [0xb3b1a9, 0xa4a8a7, 0xe4ded0],
            );
            for span in [[LEFT, -7.69, -1.85, -7.69], [-1.7, FRONT, -1.7, -7.9]] {
                let [x, z, u, v] = span;
                if !overhead {
                    self.panel(
                        span,
                        [0., HIGH],
                        rgb(0xbde3ed).gamma_multiply(0.20),
                        rgb(0xecfcff).gamma_multiply(0.27),
                    );
                    self.line([x, 0., z], [x, HIGH, z], rgb(0x6b777d), 0.02);
                    self.line([x, HIGH, z], [u, HIGH, v], rgb(0x6b777d), 0.024);
                }
                self.line([x, 0., z], [u, 0., v], rgb(0x647682), 0.035);
            }
        }
        // Cut away any bank between the playing area and the observer.
        let mut banks = Vec::new();
        if ex > -4.45 || overhead {
            banks.extend([[-5.45, -5.64, 2.], [-5.65, -1.42, 1.6]]);
        }
        if ez > -4.35 || overhead {
            for join in [-10.1, -5.25] {
                for x in [0.05, 2.05] {
                    banks.push([x, join, 2.]);
                }
            }
        }
        let distance = |[x, z, _]: [f32; 3]| (x - ex).hypot(z - ez);
        banks.sort_by(|a, b| distance(*b).total_cmp(&distance(*a)));
        for [x, join, width] in banks {
            let near = if ez > join { 1. } else { -1. };
            self.desk(x, join, width, -near);
            self.desk(x, join, width, near);
        }
    }

    fn lounge(&mut self, overhead: bool) {
        let [ex, _, ez] = self.eye;
        let high = if overhead { 0.10 } else { HIGH };
        let post = |room: &mut Self, z: f32| {
            room.block(
                [-1.85, z, -1.55, z + 0.4],
                [0., high],
                [0xe4ded3, 0xced3d5, 0xfdfaf2],
            )
        };
        if ez >= -7.5 || overhead {
            post(self, -7.9);
        }
        if ez >= -3.04 {
            post(self, -3.44);
        }
        self.shadow(-1.7, -2.55, 1.12, 0.84, 0.40);
        for x in [-2.26, -1.14] {
            for z in [-2.89, -2.21] {
                self.line([x, 0., z], [x, 0.39, z], rgb(0x7a7770), 0.032);
            }
        }
        self.block(
            [-2.21, -2.85, -1.19, -2.13],
            [0.14, 0.43],
            [0xded0b8, 0xd7c6ab, 0xf5e8d0],
        );
        let cushion = [0xf2e5cf, 0xd2c1a4, 0xfff2db];
        self.block([-2.33, -2.97, -1.07, -2.85], [0.15, 1.36], cushion);
        for x in [-2.33, -1.19] {
            self.block([x, -2.85, x + 0.12, -2.13], [0.15, 1.36], cushion);
        }
        let seam = rgb(0xa18c6b).gamma_multiply(0.42);
        for i in 1..10 {
            let y = 0.15 + i as f32 * 0.121;
            if ez < -2.97 || (ez > -2.85 && y > 0.43 && ex > -2.33 && ex < -1.07) {
                let z = if ez < -2.85 { -2.97 } else { -2.85 };
                self.line([-2.33, y, z], [-1.07, y, z], seam, 0.014);
            }
            if ex > -1.07 {
                self.line([-1.07, y, -2.97], [-1.07, y, -2.13], seam, 0.014);
            }
        }
        if ex > -1.07 {
            self.line(
                [-1.06, 0.56, -2.93],
                [-1.06, 0.56, -2.23],
                rgb(0x948675),
                0.021,
            );
            self.line(
                [-1.06, 0.56, -2.23],
                [-1.06, 0., -2.23],
                rgb(0x948675),
                0.021,
            );
        }
        if ez > -2.13 || overhead {
            self.block(
                [-1.6, -2.54, -1.18, -2.13],
                [0.68, 0.705],
                [0x9b795a, 0x82604a, 0xc4a175],
            );
        }
        if ez < -3.04 && (overhead || ex > -0.8) {
            post(self, -3.44);
        }
    }

    fn build(&mut self) {
        let [ex, ey, ez] = self.eye;
        let overhead = ey > 9.6;
        let start = if !overhead && ez < -7.5 { -7.5 } else { FRONT };
        let end = if !overhead && ez > GLASS { GLASS } else { BACK };
        self.floor(start, end);
        if !overhead {
            self.walls(start, end);
        }
        if ez < GLASS || overhead {
            self.dining(overhead);
        }
        for (x, u) in [(0., 0.6), (1.7, RIGHT)] {
            self.line([x, 0., GLASS], [u, 0., GLASS], rgb(0x858883), 0.025);
        }
        self.plant(2.76, 0.76, 1.01);
        self.plant(-4.22, -0.22, 1.55);
        if !overhead && ex > 0. && ez < GLASS {
            self.wall([0., 0., 0., GLASS], COOL);
        }
        if !overhead && ez < 0. {
            self.clock_wall();
        } else {
            self.top([-3.9, 0., 0., 0.1], 0.02, 0xefe8d9);
            self.top([-0.1, 0., 0., GLASS], 0.02, 0xefe8d9);
        }
        self.workstations(overhead);
        self.lounge(overhead);
    }
}
