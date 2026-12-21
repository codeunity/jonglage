//! The scoreboard's live view and the replay inspector have independent
//! orbits and clocks. Reviewing a rally must never freeze the live view.
use super::{Assets, Clip, Control, Replay, Skeleton, Xyz, ball_shader, office, people};
use eframe::egui::{self, Color32, FontId, Painter, Pos2, Rect, Sense, Ui, vec2};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::BTreeMap;

#[path = "viewport.rs"]
pub(super) mod viewport;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct RoomPose {
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub scale: f32,
}
impl Default for RoomPose {
    fn default() -> Self {
        Self {
            x: 0.,
            z: 0.,
            yaw: 0.,
            scale: 1.,
        }
    }
}
impl RoomPose {
    pub(super) fn valid(&self) -> bool {
        self.x.abs() <= 30.
            && self.z.abs() <= 30.
            && self.yaw.is_finite()
            && (0.25..=4.).contains(&self.scale)
    }
    fn origin(self) -> [f32; 2] {
        let (s, c) = self.yaw.sin_cos();
        let (dx, dz) = (0.1 - self.x, 5.45 - self.z);
        [
            (c * dx + s * dz) / self.scale,
            (c * dz - s * dx) / self.scale,
        ]
    }
    pub(super) fn point(self, [x, y, z]: Xyz) -> Xyz {
        let (s, c) = (0.48 + self.yaw).sin_cos();
        let [ox, oz] = self.origin();
        [
            ox + (x * c + z * s) / self.scale,
            y,
            oz + (z * c - x * s) / self.scale,
        ]
    }
    pub(super) fn local(self, [x, y, z]: Xyz) -> Xyz {
        let (s, c) = (0.48 + self.yaw).sin_cos();
        let [ox, oz] = self.origin();
        [
            self.scale * ((x - ox) * c - (z - oz) * s),
            y,
            self.scale * ((z - oz) * c + (x - ox) * s),
        ]
    }
}

pub(super) struct Graphics {
    pub office: bool,
    forest: Option<egui::TextureId>,
    ball: Option<ball_shader::BallShader>,
    viewport: Option<viewport::Viewport>,
}
impl Default for Graphics {
    fn default() -> Self {
        Self {
            office: true,
            forest: None,
            ball: None,
            viewport: None,
        }
    }
}
#[derive(Default)]
pub(super) struct LiveView {
    orbit: Orbit,
    preferred: Option<u32>,
    last_time: f64,
}
impl Replay {
    pub fn set_forest(&mut self, texture: egui::TextureId) {
        self.graphics.forest = Some(texture);
    }
    pub fn initialize_gl(&mut self, gl: &eframe::glow::Context) {
        match viewport::Viewport::new(gl) {
            Ok(viewport) => self.graphics.viewport = Some(viewport),
            Err(error) => eprintln!("Using the painter for 3D. {error}"),
        }
        match ball_shader::BallShader::new(gl) {
            Ok(ball) => self.graphics.ball = Some(ball),
            Err(error) => eprintln!("Using the standard ball renderer. {error}"),
        }
    }
    pub fn release_gl(&mut self, gl: &eframe::glow::Context) {
        if let Some(viewport) = self.graphics.viewport.take() {
            viewport.destroy(gl);
        }
        if let Some(ball) = self.graphics.ball.take() {
            ball.destroy(gl);
        }
    }
    pub fn live_controls(&mut self, ui: &mut Ui, now: f64, assets: &Assets) {
        let sources = available(&self.live, now);
        if self
            .view
            .preferred
            .is_some_and(|id| !sources.contains_key(&id))
        {
            self.view.preferred = None;
        }
        let label = self
            .view
            .preferred
            .and_then(|id| sources.get(&id))
            .map_or("Auto", |clip| clip.live_name());
        if !sources.is_empty() {
            egui::ComboBox::from_id_salt("live-source")
                .width(97.)
                .truncate()
                .selected_text(label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.view.preferred, None, "Auto")
                        .on_hover_text("Use Room when available, otherwise show one camera.");
                    if sources.contains_key(&super::world::ID) {
                        ui.selectable_value(
                            &mut self.view.preferred,
                            Some(super::world::ID),
                            "Room · calibrated cameras",
                        );
                    }
                    for (&id, clip) in &sources {
                        if !clip.fused {
                            ui.selectable_value(
                                &mut self.view.preferred,
                                Some(id),
                                clip.live_name(),
                            );
                        }
                    }
                })
                .response
                .on_hover_text("Choose the Live 3D view. This does not change scoring.");
        }
        let top = self.view.orbit.pitch > 1.45;
        if Control::new(if top { "Front" } else { "Top" })
            .size(14.)
            .button(ui, assets, "top")
        {
            self.view.orbit = if top {
                Orbit::default()
            } else {
                Orbit {
                    yaw: 0.,
                    pitch: 1.55,
                    zoom: 0.85,
                }
            };
        }
    }
    pub fn live_scene(&mut self, ui: &Ui, rect: Rect, now: f64) {
        let fresh = |c: &&Clip| c.frames.back().is_some_and(|f| now - f.t < 900.);
        let selected = self
            .view
            .preferred
            .and_then(|id| self.live.get(&id))
            .filter(fresh)
            .or_else(|| self.live.get(&super::world::ID).filter(fresh))
            .or_else(|| self.live.values().find(fresh));
        let sample = selected.map(|c| {
            // Stay on one host timeline when switching angles. A slow player
            // scan may delay only the drawing, never contact decisions.
            let newest = c.frames.back().unwrap().t;
            let target = c.display_time(now);
            self.view.last_time = self.view.last_time.max(target).min(now);
            let time = self.view.last_time.min(newest);
            let index = c.frames.partition_point(|f| f.t <= time).saturating_sub(1);
            (c, index, time)
        });
        self.view
            .orbit
            .draw(ui, rect, sample, &self.graphics, false);
        if let Some((clip, index, _)) = sample {
            self.live_badge(ui, rect, clip, index);
        }
    }

    fn live_badge(&self, ui: &Ui, rect: Rect, clip: &Clip, index: usize) {
        if rect.height() < 86. || rect.width() < 140. {
            return;
        }
        let frame = &clip.frames[index];
        let views = frame.views;
        let text = if !clip.fused {
            format!("Single camera · {}", clip.live_name())
        } else {
            let active = views.active().count();
            // Count a camera supporting both the ball and a player only once.
            let used = views
                .active()
                .filter(|id| {
                    views
                        .ball()
                        .chain(views.people())
                        .any(|source| source == *id)
                })
                .count();
            if active == 0 {
                "Room · No active cameras".into()
            } else if rect.width() < 245. {
                format!("Room · {used}/{active} used")
            } else {
                let noun = if active == 1 { "camera" } else { "cameras" };
                format!("Room · {used} of {active} {noun} used")
            }
        };
        let p = ui.painter_at(rect);
        let mut job = egui::text::LayoutJob::simple_singleline(
            text,
            FontId::proportional(14.),
            Color32::WHITE,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 40.).min(320.));
        let label = p.layout_job(job);
        let size = label.size() + vec2(20., 10.);
        let badge = Rect::from_min_size(rect.left_bottom() + vec2(10., -10. - size.y), size);
        p.rect_filled(badge, 7, Color32::from_black_alpha(181));
        p.galley(badge.min + vec2(10., 5.), label, Color32::WHITE);

        ui.interact(
            badge,
            ui.make_persistent_id("live-contributors"),
            Sense::hover(),
        )
        .on_hover_ui(|ui| {
            if !clip.fused {
                ui.strong(clip.live_name());
                ui.label(
                    "Only this camera supplies the 3D view. Room combines calibrated cameras.",
                );
                return;
            }
            let name = |id| {
                self.live.get(&id).map_or_else(
                    || format!("Camera {id}"),
                    |camera| camera.live_name().to_owned(),
                )
            };
            frame.view_details(ui, name, false);
        });
    }
}
impl super::Frame {
    pub(super) fn view_details(
        &self,
        ui: &mut Ui,
        name: impl Fn(u32) -> String + Copy,
        estimated: bool,
    ) {
        let views = self.views;
        let active = views.active().map(name).collect::<Vec<_>>();
        let ball = views.ball().map(name).collect::<Vec<_>>();
        let people = views.people().map(name).collect::<Vec<_>>();
        if estimated {
            ui.strong("Combined · estimated camera positions");
            ui.label("The ball paths in this recording provide an approximate camera layout. Positions and distances can be off.");
        } else {
            ui.strong("Room · calibrated cameras");
        }
        if !active.is_empty() {
            ui.label(format!("Active · {}", active.join(", ")));
        }
        if !ball.is_empty() {
            let role = if self.ball_estimated {
                "Ball estimate"
            } else {
                "Ball"
            };
            ui.label(format!("{role} · {}", ball.join(", ")));
        } else if self.ball.is_some() {
            ui.label("Ball · predicted without a fresh view");
        } else {
            ui.label("Ball · out of view");
        }
        if !people.is_empty() {
            ui.label(format!("Players · {}", people.join(", ")));
        } else if self.players.is_empty() {
            ui.label("Players · none detected");
        } else {
            ui.label("Players · previous poses held");
        }
        if !self.players.is_empty() {
            let held = self
                .players
                .len()
                .saturating_sub(usize::from(views.paired + views.single));
            ui.label(format!(
                "{} players with 2+ views · {} with one · {held} held",
                views.paired, views.single
            ));
            ui.label("Different cameras can see different players. Individual joints can still be estimated.");
        }
    }
}
fn available(live: &BTreeMap<u32, Clip>, now: f64) -> BTreeMap<u32, &Clip> {
    live.iter()
        .filter(|(_, clip)| clip.frames.back().is_some_and(|f| now - f.t < 900.))
        .map(|(&id, c)| (id, c))
        .collect()
}

impl Clip {
    fn live_name(&self) -> &str {
        self.name.trim_start_matches("Live · ")
    }

    pub(super) fn display_time(&self, now: f64) -> f64 {
        let end = self.frames.back().map_or(now, |f| f.t);
        if self.fused {
            return (now - super::world::DELAY).min(end);
        }
        let lag = if self.poses.back().is_some_and(|(t, _)| end - t < 800.) {
            self.pose_lag.unwrap_or(0.)
        } else {
            0.
        };
        // Advance on the laptop clock between camera deliveries. The last
        // sample is a hard limit, so a stall cannot invent a trajectory.
        (now - (lag + 70.).clamp(75., 420.)).min(end)
    }
    fn people_at(&self, index: usize, time: f64) -> Cow<'_, [Skeleton]> {
        let (start, a, stop, b) = if self.poses.is_empty() {
            let first = &self.frames[index];
            let Some(second) = self.frames.get(index + 1).filter(|f| !f.cut) else {
                return Cow::Borrowed(&first.players);
            };
            (first.t, &first.players, second.t, &second.players)
        } else {
            // Poses and ball frames arrive independently. A new pose or
            // explicit camera cut can fall between two ball frames.
            let i = self.poses.partition_point(|(t, _)| *t <= time);
            if i == 0 {
                return Cow::Borrowed(&[]);
            }
            let (t, a) = &self.poses[i - 1];
            if time - t > super::POSE_GAP {
                return Cow::Borrowed(&[]);
            }
            let Some((u, b)) = self.poses.get(i) else {
                return Cow::Borrowed(a);
            };
            (*t, a, *u, b)
        };
        if stop <= start || stop - start > super::POSE_GAP || time <= start || a.is_empty() {
            return Cow::Borrowed(a);
        }
        let weight = ((time - start) / (stop - start)).clamp(0., 1.) as f32;
        let mut out = a.clone();
        for (player, original) in out.iter_mut().zip(a) {
            let Some(next) = b.iter().find(|p| p.id == player.id) else {
                continue;
            };
            // A depth jump or a reused track id can move only some joints
            // beyond the per-joint limit. Hold the entire earlier pose if a
            // torso anchor would stay behind while its limbs kept moving.
            if [23, 24, 11, 12].into_iter().any(|i| {
                matches!((player.k.get(i), next.k.get(i)),
                    (Some(Some(p)), Some(Some(q))) if distance(*p, *q) >= 1.25)
            }) || torso_reversed(player, next)
            {
                continue;
            }
            for (p, q) in player.k.iter_mut().zip(&next.k) {
                if let (Some(p), Some(q)) = (p, q)
                    && distance(*p, *q) < 1.25
                {
                    for axis in 0..3 {
                        p[axis] += (q[axis] - p[axis]) * weight;
                    }
                }
            }
            // A wrist disappearing behind the body should travel with its
            // elbow, not stay at a fixed point in the room. Visit parents
            // first so an occluded hand follows the whole moving arm.
            for side in [0, 1] {
                for (root, tip) in [(11, 13), (13, 15), (15, 19), (23, 25), (25, 27), (27, 31)] {
                    let (root, tip) = (root + side, tip + side);
                    if next.k.get(tip).is_some_and(Option::is_some) {
                        continue;
                    }
                    if let (Some(Some(a)), Some(Some(b)), Some(Some(p))) = (
                        original.k.get(root),
                        player.k.get(root),
                        original.k.get(tip),
                    ) {
                        player.k[tip] = Some(std::array::from_fn(|i| p[i] + b[i] - a[i]));
                    }
                }
            }
        }
        Cow::Owned(out)
    }
}
fn distance(a: Xyz, b: Xyz) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

// Interpolating a left/right swap or a reversed spine shrinks the body
// through its centre. Ignore short, ambiguous axes and ordinary turns.
fn torso_reversed(a: &Skeleton, b: &Skeleton) -> bool {
    let reversed = |u: Xyz, v: Xyz| {
        let dot = |x: Xyz, y: Xyz| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
        let (uu, vv) = (dot(u, u), dot(v, v));
        uu > 0.01 && vv > 0.01 && dot(u, v) < -0.85 * (uu * vv).sqrt()
    };
    let axes = |p: &Skeleton| -> Option<(Xyz, Option<Xyz>)> {
        let joint = |i: usize| p.k.get(i).copied().flatten();
        let (left, right) = (joint(11)?, joint(12)?);
        let shoulders = std::array::from_fn(|i| right[i] - left[i]);
        let spine = joint(23)
            .zip(joint(24))
            .map(|(a, b)| std::array::from_fn(|i| (left[i] + right[i] - a[i] - b[i]) * 0.5));
        Some((shoulders, spine))
    };
    let (Some((shoulders, spine)), Some((next_shoulders, next_spine))) = (axes(a), axes(b)) else {
        return false;
    };
    reversed(shoulders, next_shoulders)
        || spine.zip(next_spine).is_some_and(|(u, v)| reversed(u, v))
}

pub(super) struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}
impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: 0.39,
            pitch: 0.37,
            zoom: 1.,
        }
    }
}
pub(super) struct Stage<'a> {
    pub painter: Painter,
    pub rect: Rect,
    pub view: &'a Orbit,
    pub room: RoomPose,
    pub forest: Option<egui::TextureId>,
}
impl Orbit {
    pub(super) fn draw(
        &mut self,
        ui: &Ui,
        rect: Rect,
        sample: Option<(&Clip, usize, f64)>,
        graphics: &Graphics,
        comparing: bool,
    ) {
        let response = ui
            .interact(
                rect,
                ui.make_persistent_id("orbit-view"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::Grab);
        let drag = response.drag_delta();
        self.yaw += drag.x * 0.009;
        self.pitch = (self.pitch + drag.y * 0.007).clamp(0.03, 1.56);
        if response.hovered() {
            self.zoom =
                (self.zoom * ui.input(|i| (i.smooth_scroll_delta.y * 0.003).exp())).clamp(0.45, 3.);
        }
        if response.double_clicked() {
            *self = Self::default();
        }
        let pose = sample.map_or(Some(RoomPose::default()), |(clip, _, _)| clip.room);
        let calibrated = sample.is_some_and(|(clip, _, _)| clip.fused) && self.pitch < 1.45;
        let room_view = Orbit {
            yaw: self.yaw - 0.58,
            pitch: (self.pitch + 0.02).min(1.55),
            zoom: (self.zoom * 1.08).min(3.),
        };
        let stage = Stage {
            painter: ui.painter_at(rect),
            view: if calibrated { &room_view } else { self },
            rect,
            room: pose.unwrap_or_default(),
            forest: graphics.forest,
        };
        let show_room = graphics.office && pose.is_some();
        if let Some((clip, index, time)) = sample {
            stage.render(clip, index, time, graphics, comparing);
        } else {
            stage.background(show_room);
            stage.badge("Waiting for camera", false);
        }
    }
}
impl Stage<'_> {
    pub(super) fn screen(&self, [x, y, z]: Xyz) -> (Pos2, f32, f32) {
        let (sy, cy) = self.view.yaw.sin_cos();
        let (sp, cp) = self.view.pitch.sin_cos();
        let (z, y) = (z - 3.6, y - 1.);
        let forward = x * sy + z * cy;
        let depth = forward * cp - y * sp;
        let scale = self.rect.width().min(self.rect.height() * 1.75) / 7.6 * self.view.zoom * 12.
            / (12. + depth).max(3.);
        (
            self.rect.center() + vec2(x * cy - z * sy, -(y * cp + forward * sp)) * scale,
            scale,
            depth,
        )
    }
    pub(super) fn eye(&self) -> Xyz {
        let (sy, cy) = self.view.yaw.sin_cos();
        let (sp, cp) = self.view.pitch.sin_cos();
        [-12. * sy * cp, 1. + 12. * sp, 3.6 - 12. * cy * cp]
    }
    pub(super) fn room_eye(&self) -> Xyz {
        self.room.local(self.eye())
    }
    pub(super) fn room_point(&self, local: Xyz) -> Xyz {
        self.room.point(local)
    }
    fn line(&self, a: Xyz, b: Xyz, width: f32, color: Color32) {
        self.painter
            .line_segment([self.screen(a).0, self.screen(b).0], (width, color));
    }
    // Painter equivalent of Surface::shadow. Project the whole footprint so
    // it stays on the floor when orbiting or switching to the overhead view.
    pub(super) fn contact(
        &self,
        mesh: &mut egui::Mesh,
        [x, _, z]: Xyz,
        rx: f32,
        rz: f32,
        alpha: f32,
    ) {
        let base = mesh.vertices.len() as u32;
        let center = self.screen([x, 0.003, z]).0;
        mesh.colored_vertex(center, office::CONTACT.gamma_multiply(alpha));
        for i in 0..24 {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 24.).sin_cos();
            let point = self.screen([x + c * rx, 0.003, z + s * rz]).0;
            mesh.colored_vertex(point, Color32::TRANSPARENT);
            mesh.add_triangle(base, base + 1 + i, base + 1 + (i + 1) % 24);
        }
    }
    fn background(&self, show_room: bool) {
        self.painter
            .rect_filled(self.rect, 0, Color32::from_rgb(12, 26, 38));
        if show_room {
            office::draw(self);
            return;
        }
        let grid = Color32::from_rgb(37, 61, 75);
        for i in -6..=6 {
            self.line([i as f32, 0., 0.], [i as f32, 0., 10.], 1., grid);
        }
        for i in 0..=10 {
            self.line([-6., 0., i as f32], [6., 0., i as f32], 1., grid);
        }
    }
    fn badge(&self, text: &str, right: bool) {
        let p = &self.painter;
        let galley = p.layout_no_wrap(text.into(), FontId::proportional(14.), Color32::WHITE);
        let size = galley.size() + vec2(20., 10.);
        let x = if right {
            self.rect.right() - size.x - 10.
        } else {
            self.rect.left() + 10.
        };
        let r = Rect::from_min_size(egui::pos2(x, self.rect.top() + 10.), size);
        p.rect_filled(r, 7, Color32::from_black_alpha(181));
        p.galley(r.min + vec2(10., 5.), galley, Color32::WHITE);
    }
    fn render(&self, clip: &Clip, index: usize, time: f64, graphics: &Graphics, comparing: bool) {
        let f = &clip.frames[index];
        let players = clip.people_at(index, time);
        let show_room = graphics.office && clip.room.is_some();
        let viewport = graphics.viewport.as_ref().filter(|v| v.active());
        let mut mesh = viewport::Surface::default();
        let mut labels = Vec::new();
        let mut marker = None;
        let count = if viewport.is_some() {
            labels = people::assemble(self, &players, Some(&mut mesh));
            labels.len()
        } else {
            self.background(show_room);
            people::draw(self, &players)
        };
        let blue = Color32::from_rgb(60, 198, 255);
        let point = |i: usize| clip.frames[i].ball.map(|[x, y, z, _]| [x, y, z]);
        let step = |i: usize| {
            let (a, b) = (&clip.frames[i - 1], &clip.frames[i]);
            let dt = b.t - a.t;
            if b.cut || !(0.0..=175.).contains(&dt) {
                return false;
            }
            matches!((point(i-1),point(i)),(Some(p),Some(q)) if distance(p,q)<0.2+0.013*dt as f32)
        };
        if let Some(mut xyz) = point(index) {
            if index + 1 < clip.frames.len() && step(index + 1) && clip.frames[index + 1].t > f.t {
                let next = point(index + 1).unwrap();
                let a = ((time - f.t) / (clip.frames[index + 1].t - f.t)).clamp(0., 1.) as f32;
                for i in 0..3 {
                    xyz[i] += a * (next[i] - xyz[i]);
                }
            }
            let mut last = xyz;
            for i in (0..=index).rev().take(120) {
                let age = (time - clip.frames[i].t) as f32;
                if age > 850. || (i < index && !step(i + 1)) {
                    break;
                }
                let Some(pos) = point(i) else {
                    break;
                };
                let fade = (1. - age / 850.).clamp(0., 1.);
                let opacity = if clip.frames[i].ball_estimated {
                    0.32
                } else {
                    0.92
                };
                let width = 1. + 3. * fade;
                let color = blue.gamma_multiply(fade * opacity);
                if viewport.is_some() {
                    mesh.line(
                        self.eye(),
                        pos,
                        last,
                        width / self.screen(pos).1.max(1.),
                        color,
                    );
                } else {
                    self.line(pos, last, width, color);
                }
                last = pos;
            }
            let (center, scale, _) = self.screen(xyz);
            let r = (scale * super::BALL_RADIUS).max(5.);
            let ground = [xyz[0], 0.004, xyz[2]];
            let height = (xyz[1] - super::BALL_RADIUS).max(0.);
            let radius = super::BALL_RADIUS * (1.4 + 0.65 * height);
            let opacity = 0.44 / (1. + height);
            if viewport.is_some() {
                mesh.shadow(ground, radius, radius, opacity);
                if height > 0.01 {
                    mesh.line(
                        self.eye(),
                        xyz,
                        ground,
                        1. / scale.max(1.),
                        blue.gamma_multiply(0.54),
                    );
                }
                if !f.ball_estimated {
                    mesh.ball(xyz, super::BALL_RADIUS);
                }
                marker = Some((center, r));
            } else {
                let mut patch = egui::Mesh::default();
                self.contact(&mut patch, ground, radius, radius, opacity);
                self.painter.add(patch);
                let ground = self.screen(ground).0;
                if height > 0.01 {
                    self.painter
                        .line_segment([center, ground], (1_f32, blue.gamma_multiply(0.6)));
                }
                ball_shader::draw(
                    &self.painter,
                    graphics.ball.as_ref(),
                    center,
                    r,
                    f.ball_estimated,
                );
            }
        }
        if let Some(viewport) = viewport {
            viewport.draw(self, office::surface(self, show_room), mesh);
            people::labels(self, labels);
            if let Some((center, r)) = marker {
                // Keep a subtle location cue even behind a chair or a foot.
                // Only a measured ball gets a solid, depth-tested sphere.
                if f.ball_estimated {
                    ball_shader::draw(&self.painter, None, center, r, true);
                } else {
                    self.painter
                        .circle_stroke(center, r + 1.5, (1.25, blue.gamma_multiply(0.65)));
                }
            }
        }
        let status = if f.views.drift {
            if clip.estimated {
                "Views disagree · approximate layout"
            } else {
                "Views disagree · check calibration"
            }
        } else if f.ball.is_none() {
            "Ball out of view"
        } else if f.ball_estimated {
            "Predicted ball"
        } else {
            "Ball tracked"
        };
        if comparing {
            let title = if self.rect.height() < 156. || self.rect.width() < 360. {
                clip.short_name().to_owned()
            } else {
                format!("{}  ·  {status}", clip.short_name())
            };
            self.badge(&title, false);
            return;
        }
        self.badge(
            &format!(
                "{count} {}  ·  {status}",
                if count == 1 { "player" } else { "players" }
            ),
            false,
        );
        if let Some(round) = clip
            .rallies
            .iter()
            .find(|r| (r.start..=r.stop).contains(&time))
        {
            self.badge(&round.score_at(time), true);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::Frame;

    #[test]
    fn floor_contacts_fade_to_the_same_outline_in_both_renderers() {
        let ctx = egui::Context::default();
        let orbit = Orbit::default();
        let stage = Stage {
            painter: ctx.layer_painter(egui::LayerId::background()),
            rect: Rect::from_min_size(Pos2::ZERO, vec2(960., 540.)),
            forest: None,
            room: RoomPose::default(),
            view: &orbit,
        };
        let center = [1., 0.8, 3.];
        let mut mesh = egui::Mesh::default();
        let mut surface = viewport::Surface::default();
        stage.contact(&mut mesh, center, 0.2, 0.16, 0.4);
        surface.shadow(center, 0.2, 0.16, 0.4);
        assert_eq!(surface.indices, mesh.indices);
        assert_eq!(surface.vertices.len(), mesh.vertices.len());
        assert!(mesh.vertices[0].color.a() > 0);
        for (i, (v, p)) in surface.vertices.iter().zip(&mesh.vertices).enumerate() {
            assert_eq!(v.color, p.color.to_array());
            assert_eq!(stage.screen(v.position).0, p.pos);
            assert!(i == 0 || p.color == Color32::TRANSPARENT);
        }
    }

    #[test]
    fn phone_view_inverts_the_office_transform() {
        let room = RoomPose {
            x: 1.75,
            z: 4.9,
            yaw: -1.43,
            scale: 0.91,
        };
        for point in [[0., 0., 0.], [-1.85, 1.3, -2.5], [1., 2., 3.]] {
            assert!(distance(room.local(room.point(point)), point) < 0.00001);
        }
        let laptop = RoomPose::default().local([0., 0., 0.]);
        assert!(distance(laptop, [2.43, 0., -4.88]) < 0.01);
    }

    fn person(id: i64, x: f32) -> Skeleton {
        Skeleton {
            id,
            k: vec![Some([x, 1., 2.])],
            color: None,
            appearance: None,
            faded: false,
        }
    }
    #[test]
    fn a_pose_or_cut_between_ball_frames_takes_effect_on_its_own_clock() {
        let mut clip = Clip::default();
        clip.frames.push_back(Frame {
            t: 1000.,
            ..Default::default()
        });
        clip.poses.push_back((1010., vec![person(1, 0.)]));
        assert!(clip.people_at(0, 1000.).is_empty());
        assert_eq!(clip.people_at(0, 1015.)[0].id, 1);
        clip.poses.push_back((1020., vec![]));
        assert!(clip.people_at(0, 1021.).is_empty());
        clip.poses.push_back((1030., vec![person(2, 0.)]));
        assert_eq!(clip.people_at(0, 1031.)[0].id, 2);
    }

    #[test]
    fn a_slow_phone_scan_still_blends_and_an_occluded_wrist_follows_its_elbow() {
        let mut a = person(9, 0.);
        a.k.resize(33, None);
        a.k[11] = Some([0., 1.4, 2.]);
        a.k[13] = Some([0., 1.1, 2.]);
        a.k[15] = Some([0., 0.9, 1.8]);
        let mut b = a.clone();
        b.k[11] = Some([0.6, 1.4, 2.]);
        b.k[13] = None;
        b.k[15] = None;
        let mut clip = Clip::default();
        clip.poses.push_back((1000., vec![a]));
        clip.poses.push_back((1500., vec![b]));
        for i in [11, 13, 15] {
            assert!((clip.people_at(0, 1250.)[0].k[i].unwrap()[0] - 0.3).abs() < 0.0001);
        }
        clip.frames.push_back(Frame {
            t: 1940.,
            ..Default::default()
        });
        assert_eq!(clip.people_at(0, 1940.).len(), 1);
        clip.frames.push_back(Frame {
            t: 2100.,
            ..Default::default()
        });
        assert!(clip.people_at(1, 2100.).is_empty());
    }

    #[test]
    fn same_id_depth_jump_cannot_pull_the_head_away_from_the_torso() {
        let mut a = person(1, 0.);
        a.k.resize(33, None);
        a.k[23] = Some([0., 0.5, 2.]);
        let mut b = a.clone();
        b.k[0] = Some([0., 1., 3.]);
        b.k[23] = Some([0., 0.5, 3.6]);
        let mut clip = Clip::default();
        clip.poses.push_back((1000., vec![a.clone()]));
        clip.poses.push_back((1150., vec![b]));
        assert_eq!(clip.people_at(0, 1075.)[0].k, a.k);
    }

    #[test]
    fn same_id_reversal_holds_the_pose_but_a_lean_still_blends() {
        let mut a = person(11, 0.);
        a.k.resize(33, None);
        a.k[11] = Some([-0.18, 1., 2.]);
        a.k[12] = Some([0.18, 1., 2.]);
        a.k[23] = Some([-0.1, 0.5, 2.]);
        a.k[24] = Some([0.1, 0.5, 2.]);
        let mut clip = Clip::default();
        clip.poses.push_back((1000., vec![a.clone()]));
        let mut b = a.clone();
        b.k.swap(11, 12);
        clip.poses.push_back((1150., vec![b]));
        assert_eq!(clip.people_at(0, 1075.)[0].k, a.k);
        let mut flipped = a.clone();
        flipped.k[11] = Some([-0.18, 0., 2.]);
        flipped.k[12] = Some([0.18, 0., 2.]);
        clip.poses[1].1[0] = flipped;
        assert_eq!(clip.people_at(0, 1075.)[0].k, a.k);
        clip.poses[1].1[0].k[11] = Some([-0.18, 0.875, 2.25]);
        clip.poses[1].1[0].k[12] = Some([0.18, 0.875, 2.25]);
        assert_eq!(
            clip.people_at(0, 1075.)[0].k[11],
            Some([-0.18, 0.9375, 2.125])
        );
    }

    #[test]
    fn blend_players_on_the_capture_timeline_without_mixing_ids_or_crossing_gaps() {
        let mut clip = Clip::default();
        clip.frames.push_back(Frame {
            t: 1000.,
            ..Default::default()
        });
        clip.poses
            .push_back((900., vec![person(1, 0.), person(2, 1.)]));
        clip.poses
            .push_back((1100., vec![person(9, 0.8), person(1, 0.4)]));
        let at = clip.people_at(0, 1000.);
        assert_eq!(at[0].k[0].unwrap()[0], 0.2);
        assert_eq!(at[1].k[0].unwrap()[0], 1.);
        clip.poses[1].0 = 1500.;
        assert_eq!(clip.people_at(0, 1000.)[0].k[0].unwrap()[0], 0.);
    }
    #[test]
    fn live_view_ignores_stale_sources_and_bounds_pose_wait() {
        let mut clip = Clip {
            pose_lag: Some(600.),
            ..Default::default()
        };
        clip.frames.push_back(Frame {
            t: 3400.,
            ..Default::default()
        });
        clip.poses.push_back((2800., vec![person(1, 0.)]));
        assert_eq!(clip.display_time(3420.), 3000.);
        assert_eq!(clip.display_time(3436.), 3016.);
        assert_eq!(clip.display_time(3980.), 3400.);
        let cameras = BTreeMap::from([(0, clip)]);
        assert_eq!(available(&cameras, 3420.).len(), 1);
        assert!(available(&cameras, 4500.).is_empty());
    }
}
