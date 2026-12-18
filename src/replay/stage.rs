//! The scoreboard's live view and the replay inspector have independent
//! orbits and clocks. Reviewing a rally must never freeze the live view.
use super::{Assets, Clip, Control, Replay, Skeleton, Xyz, ball_shader, office, people};
use eframe::egui::{self, Color32, FontId, Painter, Pos2, Rect, Sense, Ui, vec2};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::BTreeMap;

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
    fn point(self, [x, y, z]: Xyz) -> Xyz {
        let (s, c) = (0.48 + self.yaw).sin_cos();
        let [ox, oz] = self.origin();
        [
            ox + (x * c + z * s) / self.scale,
            y,
            oz + (z * c - x * s) / self.scale,
        ]
    }
    fn local(self, [x, y, z]: Xyz) -> Xyz {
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
}
impl Default for Graphics {
    fn default() -> Self {
        Self {
            office: true,
            forest: None,
            ball: None,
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
        match ball_shader::BallShader::new(gl) {
            Ok(ball) => self.graphics.ball = Some(ball),
            Err(error) => eprintln!("Using the standard ball renderer. {error}"),
        }
    }
    pub fn release_gl(&mut self, gl: &eframe::glow::Context) {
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
            .or_else(|| sources.keys().next().copied())
            .and_then(|id| sources.get(&id))
            .map_or("Auto", |clip| clip.name.trim_start_matches("Live · "));
        if !sources.is_empty() {
            egui::ComboBox::from_id_salt("live-source")
                .width(97.)
                .truncate()
                .selected_text(label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.view.preferred, None, "Auto");
                    for (&id, clip) in &sources {
                        ui.selectable_value(
                            &mut self.view.preferred,
                            Some(id),
                            clip.name.trim_start_matches("Live · "),
                        );
                    }
                });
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
        self.view.orbit.draw(ui, rect, sample, &self.graphics);
    }
}
fn available(live: &BTreeMap<u32, Clip>, now: f64) -> BTreeMap<u32, &Clip> {
    live.iter()
        .filter(|(_, clip)| clip.frames.back().is_some_and(|f| now - f.t < 900.))
        .map(|(&id, c)| (id, c))
        .collect()
}

impl Clip {
    pub(super) fn display_time(&self, now: f64) -> f64 {
        let end = self.frames.back().map_or(now, |f| f.t);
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
            let i = self.poses.partition_point(|(t, _)| *t <= time);
            if i == 0 || i == self.poses.len() {
                return Cow::Borrowed(self.players(index));
            }
            let ((t, a), (u, b)) = (&self.poses[i - 1], &self.poses[i]);
            (*t, a, *u, b)
        };
        if stop <= start || stop - start > 400. || time <= start || a.is_empty() {
            return Cow::Borrowed(self.players(index));
        }
        let weight = ((time - start) / (stop - start)).clamp(0., 1.) as f32;
        let mut out = a.clone();
        for player in &mut out {
            let Some(next) = b.iter().find(|p| p.id == player.id) else {
                continue;
            };
            for (p, q) in player.k.iter_mut().zip(&next.k) {
                if let (Some(p), Some(q)) = (p, q)
                    && distance(*p, *q) < 1.25
                {
                    for axis in 0..3 {
                        p[axis] += (q[axis] - p[axis]) * weight;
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
        let stage = Stage {
            painter: ui.painter_at(rect),
            view: self,
            rect,
            room: pose.unwrap_or_default(),
            forest: graphics.forest,
        };
        let show_room = graphics.office && pose.is_some();
        stage.background(show_room);
        if let Some((clip, index, time)) = sample {
            stage.render(clip, index, time, graphics);
        } else {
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
    fn render(&self, clip: &Clip, index: usize, time: f64, graphics: &Graphics) {
        let f = &clip.frames[index];
        let players = clip.people_at(index, time);
        let count = people::draw(self, &players);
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
                self.line(
                    pos,
                    last,
                    1. + 3. * fade,
                    blue.gamma_multiply(fade * opacity),
                );
                last = pos;
            }
            let (center, scale, _) = self.screen(xyz);
            let r = (scale * 0.092).max(5.);
            let ground = self.screen([xyz[0], 0., xyz[2]]).0;
            self.painter.add(egui::epaint::EllipseShape::filled(
                ground,
                vec2(r * 1.35, r * 0.56),
                Color32::from_black_alpha(97),
            ));
            self.painter
                .line_segment([center, ground], (1_f32, blue.gamma_multiply(0.6)));
            ball_shader::draw(
                &self.painter,
                graphics.ball.as_ref(),
                center,
                r,
                f.ball_estimated,
            );
        }
        let status = if f.ball.is_none() {
            "Ball out of view"
        } else if f.ball_estimated {
            "Predicted ball"
        } else {
            "Ball tracked"
        };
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
            self.badge(
                &format!("{} touches", round.points.partition_point(|t| *t <= time)),
                true,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::Frame;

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
