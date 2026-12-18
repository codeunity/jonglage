use super::*;

pub fn clock(ms: f64) -> String {
    let secs = (ms / 1000.) as u32;
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

impl Dashboard {
    pub(super) fn page(&mut self, ui: &mut Ui, now: f64) {
        let page = ui.max_rect();
        let w = page.width();
        let h = page.height();
        let pad = ((h - 500.) * 0.095).clamp(12., 44.);
        let width = (w - 2. * (w * 0.025).clamp(14., 56.)).min(2300.);
        let x = page.center().x - width * 0.5;
        let nav = area(x, page.top(), width, (h * 0.097).clamp(56., 78.));
        let p = ui.painter();
        p.rect_filled(
            area(page.left(), page.top(), w, nav.height()),
            0,
            Color::from_rgb(11, 15, 20),
        );
        p.hline(page.x_range(), nav.bottom(), Stroke::new(1_f32, LINE));
        self.header(ui, nav, now);
        let y = nav.bottom() + pad;
        let gap = (h * 0.026).clamp(13., 22.);
        let bottom = page.bottom() - pad;
        let summary = (h * 0.095).clamp(56., 94.);
        let height = bottom - y - summary - gap;
        let left = ((width - gap) * 0.455).max(447.);
        self.scoreboard(ui, area(x, y, left, height), now);
        self.stage_panel(ui, area(x + left + gap, y, width - left - gap, height), now);
        self.summary(ui, area(x, bottom - summary, width, summary));
        let error = self
            .phone_error
            .clone()
            .or_else(|| self.board.recording_error.clone())
            .or_else(|| self.sound.error());
        if let Some(text) = self.message.as_ref().or(error.as_ref()) {
            let toast = area(x, bottom - 56., width, 56.);
            let p = ui.painter();
            p.rect_filled(toast, 12, SURFACE);
            outline(p, toast, 12, WARM);
            let clipped = p.with_clip_rect(toast.shrink2(vec2(54., 0.)).with_min_x(x + 16.));
            clipped.text(
                toast.left_center() + vec2(16., 0.),
                LEFT,
                text,
                regular(15.),
                WHITE,
            );
            if self.message.is_some()
                && Control::new("")
                    .icon("x")
                    .kind(Kind::Plain)
                    .tip("Dismiss")
                    .draw(
                        ui,
                        &self.assets,
                        centered(toast.right_center() - vec2(27., 0.), 36., 36.),
                        "dismiss",
                    )
            {
                self.message = None;
            }
        }
    }

    fn header(&mut self, ui: &Ui, r: Rect, now: f64) {
        let p = ui.painter();
        let y = r.center().y;
        let x = r.left();
        self.assets.icon(p, "logo", pos2(x + 77., y), 154., WHITE);
        p.vline(
            x + 176.,
            y - 13.0..=y + 13.,
            Stroke::new(1_f32, white_overlay(55)),
        );
        p.text(pos2(x + 196., y), LEFT, "Jonglage", bold(22.), WHITE);
        let end = r.right();
        if Control::new("")
            .icon(if self.fullscreen {
                "minimize"
            } else {
                "maximize"
            })
            .tip(if self.fullscreen {
                "Exit fullscreen (Esc)"
            } else {
                "Fullscreen scoreboard (F11)"
            })
            .kind(Kind::Plain)
            .draw(
                ui,
                &self.assets,
                centered(pos2(end - 20., y), 40., 40.),
                "fullscreen",
            )
        {
            self.set_fullscreen(ui.ctx(), !self.fullscreen);
        }
        if Control::new("Sounds")
            .icon("audio-lines")
            .kind(Kind::Plain)
            .draw(
                ui,
                &self.assets,
                centered(pos2(end - 104., y), 114., 40.),
                "sounds",
            )
        {
            self.speakers = Sound::speakers();
            self.dialog = Some(Dialog::Audio);
        }
        if Control::new("")
            .icon("circle-help")
            .kind(Kind::Plain)
            .tip("How to play")
            .draw(
                ui,
                &self.assets,
                centered(pos2(end - 186., y), 40., 40.),
                "help",
            )
        {
            self.dialog = Some(Dialog::Help);
        }
        let enabled = self.board.recording.is_some()
            || (!self.board.cameras.is_empty() && !self.board.saving);
        let label = if let Some(start) = self.board.recording {
            format!("Stop  {}", clock(now - start))
        } else if self.board.saving {
            "Saving…".into()
        } else if self.board.tracking {
            "Video".into()
        } else {
            "Record".into()
        };
        let width = if self.board.recording.is_some() {
            144.
        } else {
            110.
        };
        let n = self
            .board
            .cameras
            .values()
            .filter(|camera| camera.fresh(now))
            .count();
        let cams = if n == 0 {
            "Cameras".into()
        } else {
            format!("Cameras  {n}")
        };
        if Control::new(&cams)
            .icon("video")
            .size(15.)
            .kind(Kind::Normal)
            .tip("Cameras, pairing and timing")
            .draw(
                ui,
                &self.assets,
                centered(pos2(end - 212. - width - 77., y), 136., 40.),
                "cameras",
            )
        {
            self.dialog = Some(Dialog::Cameras);
        }
        if Control::new(&label)
            .icon(if self.board.recording.is_some() {
                "circle-stop"
            } else {
                "circle-dot"
            })
            .kind(if self.board.recording.is_some() {
                Kind::Selected
            } else {
                Kind::Plain
            })
            .enabled(enabled)
            .tip(if self.board.recording.is_some() {
                "Stop recording"
            } else if self.board.tracking {
                "Tracking is auto-saved. Click to record video too. Change auto-save in Replay."
            } else if enabled {
                "Record video and tracking for up to 15 minutes"
            } else {
                "Start a camera to record"
            })
            .draw(
                ui,
                &self.assets,
                centered(pos2(end - 212. - width * 0.5, y), width, 40.),
                "record",
            )
        {
            self.toggle_record(now);
        }
    }

    fn scoreboard(&mut self, ui: &Ui, r: Rect, now: f64) {
        let p = ui.painter();
        let assets = &self.assets;
        let w = r.width();
        let h = r.height();
        let cx = r.center().x;
        let image_ratio = assets.forest.aspect_ratio();
        let u = (w / h / image_ratio).min(1.);
        let v = (image_ratio * h / w).min(1.);
        let uv = area(0., (1. - v) * 0.5, u, v);
        p.add(
            egui::epaint::RectShape::filled(r, 20, Color::from_gray(214))
                .with_texture(assets.forest.id(), uv),
        );
        p.rect_filled(r, 20, Color::from_black_alpha(38));
        outline(p, r, 20, LINE);

        let top = r.top() + (h * 0.083).clamp(34., 50.);
        let inset = (w * 0.043).clamp(18., 34.);
        p.text(
            pos2(r.left() + inset, top),
            LEFT,
            format!("Round {}", self.board.rounds + 1),
            bold(if w < 480. { 17. } else { 20. }),
            WHITE,
        );
        let timer = p.text(
            pos2(r.right() - inset, top),
            RIGHT,
            clock(self.board.elapsed),
            regular(19.),
            WHITE,
        );
        assets.icon(p, "timer", pos2(timer.left() - 18., top), 18., LIGHT);
        let switch = centered(pos2(cx, top), 204., 42.);
        p.rect_filled(switch, 11, Color::from_black_alpha(110));
        outline(p, switch, 11, LINE);
        for (team, icon, title, tip) in [
            (
                true,
                "users",
                "Team",
                "Only a different player can score next",
            ),
            (false, "user-round", "Solo", "Every legal touch counts"),
        ] {
            let side = centered(pos2(cx + if team { -49. } else { 49. }, top), 98., 34.);
            if Control::new(title)
                .icon(icon)
                .size(15.)
                .kind(if self.settings.team == team {
                    Kind::Selected
                } else {
                    Kind::Plain
                })
                .tip(tip)
                .draw(ui, assets, side, title)
            {
                self.settings.team = team;
            }
        }

        let compact = h < 505. || w < 490.;
        let buttons_h = (h * 0.109).clamp(46., 66.);
        let small_h = if compact { 31. } else { 36. };
        let lower = r.bottom() - if compact { 13. } else { 23. } - small_h * 0.5;
        let upper = lower - small_h * 0.5 - if compact { 9. } else { 14. } - buttons_h * 0.5;
        let first = top + 22.;
        let end = upper - buttons_h * 0.5;
        let space = end - first;
        let cy = first + space * 0.435;
        let status_y = first + space * 0.10;
        let size = if compact { 16. } else { 18. };
        let (state, tint) = if self.board.paused {
            ("Paused".to_owned(), WARM)
        } else if let Some(t) = self.board.loss_remaining {
            (format!("Ball lost  ·  Reset in {:.1} s", t / 1000.), WARM)
        } else if self.board.score > 0 {
            ("In play".into(), GREEN)
        } else {
            ("Waiting for ball".into(), WARM)
        };
        let status = p.text(pos2(cx + 8., status_y), CENTER, state, bold(size), tint);
        let dot = pos2(status.left() - 13., status_y);
        p.circle_filled(dot, 9., tint.gamma_multiply(0.10));
        p.circle_filled(dot, 4., tint);

        let score = self.board.score.to_string();
        let score_size = (space * 0.66).min(w * 0.42 / (0.58 * score.len() as f32).max(1.));
        let galley = p.layout_no_wrap(score, bold(score_size), WHITE);
        let offset = (galley.size().x * 0.5 + 0.08 * w).max(w.min(870.) * 0.204);
        // Center the visible number, excluding the font's ascender/descender.
        let ink = galley.mesh_bounds;
        p.galley(pos2(cx, cy) - ink.center().to_vec2(), galley, WHITE);
        for (sign, name, tip) in [
            (-1, "minus", "Subtract one (−)"),
            (1, "plus", "Add one (+)"),
        ] {
            let d = (w * 0.063).clamp(41., 58.);
            if Control::new("")
                .icon(name)
                .tip(tip)
                .kind(Kind::Circle)
                .enabled(sign > 0 || self.board.score > 0)
                .draw(
                    ui,
                    assets,
                    centered(pos2(cx + offset * sign as f32, cy), d, d),
                    name,
                )
            {
                self.act(Action::Adjust(sign), now);
            }
        }
        let unit = first + space * 0.77;
        p.text(
            pos2(cx, unit),
            CENTER,
            if self.board.score == 1 {
                "Touch"
            } else {
                "Touches"
            },
            bold(if compact { 20. } else { 25. }),
            WHITE,
        );
        let hint = if self.board.paused {
            "Press Space to resume"
        } else if let Some(c) = self.board.last_call.filter(|c| {
            now - c.time < 2400.
                && matches!(
                    c.kind,
                    "lost" | "floor" | "hand" | "reset" | "undo" | "ceiling"
                )
        }) {
            c.evidence
        } else if self.settings.team {
            "Only a different player can score next"
        } else {
            "Every legal touch counts"
        };
        let note = pos2(cx, unit + if compact { 24. } else { 31. });
        let font = regular(if compact { 15. } else { 17. });
        p.text(
            note + vec2(0., 1.),
            CENTER,
            hint,
            font.clone(),
            Color::BLACK,
        );
        p.text(note, CENTER, hint, font, LIGHT);
        let bw = ((w - 48.) * 0.5).min(222.);
        let muted = self.settings.muted;
        if Control::new(if muted { "Unmute" } else { "Mute" })
            .icon(if muted { "volume-x" } else { "volume-2" })
            .key("M")
            .kind(if muted { Kind::Muted } else { Kind::Primary })
            .size(if compact { 18. } else { 22. })
            .draw(
                ui,
                assets,
                centered(pos2(cx - bw * 0.5 - 7., upper), bw, buttons_h),
                "mute",
            )
        {
            self.settings.muted = !muted;
        }
        let paused = self.board.paused;
        if Control::new(if paused { "Resume" } else { "Pause" })
            .icon(if paused { "play" } else { "pause" })
            .key("Space")
            .kind(Kind::Glass)
            .size(17.)
            .draw(
                ui,
                assets,
                centered(pos2(cx + bw * 0.5 + 7., upper), bw, buttons_h.min(55.)),
                "pause",
            )
        {
            self.act(Action::Pause, now);
        }
        let undo = self.board.can_undo && self.board.score == 0;
        for (i, (label, icon, key, kind)) in [
            (
                if undo { "Undo reset" } else { "Reset round" },
                "",
                if undo { "" } else { "R" },
                "reset",
            ),
            ("Floor", "arrow-down-to-line", "F", "floor"),
            ("Hand", "hand", "H", "hand"),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = centered(pos2(cx + (i as f32 - 1.) * 144., lower), 142., small_h);
            if Control::new(label)
                .icon(icon)
                .key(key)
                .kind(Kind::Plain)
                .size(15.)
                .draw(ui, assets, rect, kind)
            {
                self.act(
                    if undo && i == 0 {
                        Action::Undo
                    } else {
                        Action::Reset(kind)
                    },
                    now,
                );
            }
        }
    }

    fn summary(&mut self, ui: &Ui, r: Rect) {
        let resp = ui
            .interact(r, ui.make_persistent_id("rounds"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = ui.painter();
        p.rect_filled(r, 18, if resp.hovered() { SURFACE } else { TILE });
        outline(p, r, 18, LINE);
        let width = r.width() / 3.;
        let pad = (width * 0.095).min(38.);
        let y = r.center().y;
        let score = |n: Option<u32>| n.map_or_else(|| "—".into(), |s| s.to_string());
        for (i, (icon, title, value)) in [
            ("trophy", "Best round", score(self.board.best)),
            ("history", "Last round", score(self.board.last)),
            (
                "chart-no-axes-column",
                "Rounds played",
                self.board.rounds.to_string(),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let x = r.left() + i as f32 * width;
            if i > 0 {
                p.vline(x, y - 17.0..=y + 17., Stroke::new(1_f32, LINE));
            }
            self.assets
                .icon(p, icon, pos2(x + pad + 12., y), 23., ORANGE);
            p.text(pos2(x + pad + 39., y), LEFT, title, regular(18.), LIGHT);
            p.text(pos2(x + width - pad, y), RIGHT, value, bold(29.), WHITE);
        }
        if resp
            .on_hover_text("View rounds and referee decisions")
            .clicked()
        {
            self.dialog = Some(Dialog::History);
        }
    }
}

impl Dashboard {
    fn stage_panel(&mut self, ui: &mut Ui, r: Rect, now: f64) {
        let pad = (r.width() * 0.03).clamp(12., 22.);
        let inner = r.shrink(pad);
        let p = ui.painter().clone();
        p.rect_filled(r, 20, TILE);
        outline(&p, r, 20, LINE);
        let short = inner.width() < 445.;
        let y = inner.top() + 19.;
        let label = if short { "3D" } else { "Live 3D" };
        self.assets
            .icon(&p, "box", pos2(inner.left() + 12., y), 23., ORANGE);
        p.text(pos2(inner.left() + 33., y), LEFT, label, bold(21.), WHITE);
        let replay = centered(pos2(inner.right() - 46., y), 92., 36.);
        if self.board.tracking {
            p.circle_filled(replay.left_center() - vec2(6., 0.), 3., GREEN);
        }
        if Control::new("Replay")
            .icon("history")
            .size(14.)
            .tip(if self.board.tracking {
                "Auto-saving tracking · Open replay"
            } else {
                "Replay and auto-save settings"
            })
            .draw(ui, &self.assets, replay, "replay")
        {
            self.replay.open();
            self.dialog = Some(Dialog::Replay);
        }
        let offset = if short { 77. } else { 131. };
        let nav = area(
            inner.left() + offset,
            y - 19.,
            inner.width() - offset - 97.,
            38.,
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(nav)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().button_padding = vec2(8., 4.);
                ui.spacing_mut().interact_size.y = 32.;
                self.replay.live_controls(ui, now, &self.assets);
            },
        );
        let count = self.board.cameras.len();
        let foot = if count == 0 {
            44.
        } else {
            (r.height() * 0.155).clamp(62., 112.)
        };
        let bar = area(inner.left(), inner.bottom() - foot, inner.width(), foot);
        let scene = Rect::from_min_max(
            pos2(inner.left(), y + 19. + pad * 0.68),
            pos2(inner.right(), bar.top() - pad * 0.70),
        );
        self.replay.live_scene(ui, scene, now);
        outline(&p, scene, 0, LINE);
        if count == 0 {
            let width = (bar.width() - 10.) * 0.5;
            if Control::new(if short {
                "Laptop"
            } else {
                "Enable laptop camera"
            })
            .icon("video")
            .size(15.)
            .draw(
                ui,
                &self.assets,
                bar.with_max_x(bar.left() + width),
                "start-laptop",
            ) {
                self.toggle_laptop();
            }
            if Control::new(if short {
                "Add phone"
            } else {
                "Add phone camera"
            })
            .icon("smartphone")
            .size(15.)
            .kind(Kind::Primary)
            .draw(
                ui,
                &self.assets,
                bar.with_min_x(bar.right() - width),
                "add-phone",
            ) {
                self.dialog = Some(Dialog::Pair);
            }
        } else {
            let slots = count.min(4);
            let width = (bar.width() + 8.) / (slots as f32).max(2.) - 8.;
            for (i, &id) in self.board.cameras.keys().take(slots).enumerate() {
                let tile = area(bar.left() + (width + 8.) * i as f32, bar.top(), width, foot);
                if self.camera_tile(ui, id, tile, now) {
                    self.dialog = Some(Dialog::Camera(id));
                }
            }
            if slots == 1 {
                let b = bar.with_min_x(bar.left() + width + 8.);
                if Control::new("Add phone").icon("smartphone").size(15.).draw(
                    ui,
                    &self.assets,
                    centered(b.center(), b.width(), 42.),
                    "add-phone",
                ) {
                    self.dialog = Some(Dialog::Pair);
                }
            }
        }
    }

    fn camera_tile(&self, ui: &Ui, id: u32, r: Rect, now: f64) -> bool {
        let p = ui.painter();
        let cam = &self.board.cameras[&id];
        let response = ui
            .interact(r, ui.make_persistent_id(("view", id)), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let hovered = response.hovered() || response.has_focus();
        self.preview(p, id, r, now);
        let tile = p.with_clip_rect(r.shrink(1.));
        let fresh = cam.fresh(now);
        let warning = cam.warning(now);
        let ink = if fresh && warning.is_none() {
            GREEN
        } else {
            WARM
        };
        let narrow = r.width() < 120.;
        let name = if narrow {
            cam.name.replace("Phone ", "#")
        } else {
            cam.name.clone()
        };
        let label = area(
            r.left() + 4.,
            r.top() + 4.,
            if narrow { r.width() - 8. } else { 84. },
            21.,
        );
        tile.rect_filled(label, 6, Color::from_black_alpha(186));
        tile.circle_filled(label.left_center() + vec2(10., 0.), 3.2, ink);
        tile.text(
            label.left_center() + vec2(19., 0.),
            LEFT,
            name,
            bold(13.),
            WHITE,
        );
        if r.width() > 120. {
            self.assets.icon(
                &tile,
                "maximize",
                r.right_top() + vec2(-15., 15.),
                14.,
                LIGHT,
            );
        }
        let ms = if fresh {
            format!("{:.0} ms", cam.timing.age)
        } else {
            "Idle".into()
        };
        let detail = if r.width() > 250. && fresh {
            format!("{}   ·   {:.0} fps   ·   {ms}", cam.transport(), cam.fps)
        } else if r.width() > 115. && fresh {
            format!(
                "{}   {ms}",
                if cam.transport() == "WebSocket" {
                    "WS"
                } else {
                    cam.transport()
                }
            )
        } else {
            ms
        };
        let info = tile.layout_no_wrap(detail, regular(13.), WHITE);
        let badge = area(r.left() + 4., r.bottom() - 25., info.size().x + 14., 21.);
        tile.rect_filled(badge, 6, Color::from_black_alpha(190));
        tile.galley(badge.center() - info.size() * 0.5, info, WHITE);
        outline(
            p,
            r,
            10,
            if hovered {
                WARM
            } else if warning.is_some() {
                ORANGE
            } else {
                LINE
            },
        );
        response
            .on_hover_text(warning.unwrap_or("Open preview and frame timings"))
            .clicked()
    }
    pub(super) fn cameras(&mut self, ui: &Ui, r: Rect, now: f64) {
        let p = ui.painter();
        let compact = r.height() < 500.;
        let inner = r;
        let w = inner.width();
        let x = inner.left();
        let y = inner.top() + 12.;
        let count = self.board.cameras.len();
        let active = self.board.cameras.values().filter(|c| c.fresh(now)).count();
        p.text(
            pos2(x, y),
            LEFT,
            "Select a preview for timing details",
            regular(15.),
            LIGHT,
        );
        let state = p.text(
            pos2(inner.right(), y),
            RIGHT,
            format!("{active} active"),
            regular(15.),
            MUTED,
        );
        p.circle_filled(
            state.left_center() - vec2(11., 0.),
            3.5,
            if active == 0 { MUTED } else { GREEN },
        );

        let gap = if compact { 9. } else { 13. };
        let bh = if compact { 38. } else { 46. };
        let help_h = if r.height() < 460. { 0. } else { 48. };
        let pair = area(x, inner.bottom() - help_h - 57., w, 57.);
        let laptop = area(x, pair.top() - gap - bh, w, bh);
        let top = y + 13. + gap;
        let views = area(x, top, w, laptop.top() - gap - top);
        if count == 0 {
            p.rect_filled(views, 12, Color::from_rgb(9, 14, 20));
            let grid = p.with_clip_rect(views.shrink(5.));
            for i in -20..=20 {
                let d = i as f32 * 32.;
                let stroke = Stroke::new(1_f32, white_overlay(9));
                grid.hline(views.x_range(), views.center().y + d, stroke);
                grid.vline(views.center().x + d, views.y_range(), stroke);
            }
            outline(p, views, 12, LINE);
            self.assets
                .icon(p, "video-off", views.center() - vec2(0., 14.), 34., MUTED);
            p.text(
                views.center() + vec2(0., 21.),
                CENTER,
                "Camera off",
                regular(16.),
                MUTED,
            );
        } else {
            let columns = if count == 1 {
                1
            } else if count <= 4 {
                2
            } else {
                3
            };
            let rows = count.div_ceil(columns);
            let step = (views.size() + Vec2::splat(6.)) / vec2(columns as f32, rows as f32);
            for (i, &id) in self.board.cameras.keys().enumerate() {
                let r = Rect::from_min_size(
                    views.min + step * vec2((i % columns) as f32, (i / columns) as f32),
                    step - Vec2::splat(6.),
                );
                if self.camera_tile(ui, id, r, now) {
                    self.dialog = Some(Dialog::Camera(id));
                }
            }
        }
        let running = self.board.cameras.contains_key(&0);
        if Control::new(if running {
            "Stop laptop camera"
        } else {
            "Enable laptop camera"
        })
        .icon(if running { "video-off" } else { "video" })
        .size(if w < 280. { 14. } else { 16. })
        .draw(
            ui,
            &self.assets,
            laptop.with_max_x(laptop.right() - 45.),
            "laptop",
        ) {
            self.toggle_laptop();
        }
        if Control::new("")
            .icon("chevron-right")
            .tip("Select laptop camera")
            .draw(
                ui,
                &self.assets,
                laptop.with_min_x(laptop.right() - 38.),
                "device",
            )
        {
            self.refresh_devices();
            self.dialog = Some(Dialog::Device);
        }
        let resp = ui
            .interact(pair, ui.make_persistent_id("pair"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        p.hline(pair.x_range(), pair.top(), Stroke::new(1_f32, LINE));
        let y = pair.center().y + 6.;
        self.assets
            .icon(p, "smartphone", pos2(x + 12., y), 25., ORANGE);
        p.text(
            pos2(x + 38., y - 10.),
            LEFT,
            "Add phone camera",
            bold(16.),
            if resp.hovered() { WARM } else { WHITE },
        );
        p.text(
            pos2(x + 38., y + 11.),
            LEFT,
            "Cover another angle",
            regular(15.),
            MUTED,
        );
        self.assets
            .icon(p, "chevron-right", pos2(pair.right() - 10., y), 18., MUTED);
        if resp.clicked() {
            self.dialog = Some(Dialog::Pair);
        }
        if help_h > 0. {
            let hint = if let Some(warning) =
                self.board.cameras.values().find_map(|c| c.warning(now))
            {
                warning
            } else if count > 0 {
                "Aim each camera at the same group from a different angle. Keep hands and feet visible."
            } else {
                "Keep hands and feet in view. Add a side angle to cover blind spots."
            };
            let text = p.layout(
                hint.into(),
                regular(if w < 280. { 14. } else { 15. }),
                MUTED,
                w,
            );
            p.galley(pair.left_bottom() + vec2(0., 11.), text, MUTED);
        }
    }

    pub(super) fn preview(&self, p: &egui::Painter, id: u32, r: Rect, now: f64) {
        p.rect_filled(r, 10, Color::from_rgb(8, 13, 18));
        if let Some(feed) = self.feeds.get(&id).filter(|f| now - f.at < 1800.) {
            let size = feed.texture.size_vec2();
            let scale = (r.width() / size.x).min(r.height() / size.y);
            let img = Rect::from_center_size(r.center(), size * scale);
            p.add(
                egui::epaint::RectShape::filled(img, 9, WHITE)
                    .with_texture(feed.texture.id(), area(0., 0., 1., 1.)),
            );
            if let Some([x, y, radius]) = feed.mark {
                p.with_clip_rect(img.intersect(p.clip_rect()))
                    .circle_stroke(
                        img.min + vec2(x, y) * img.size(),
                        (radius * img.width() + 2.).max(4.),
                        Stroke::new(2_f32, ORANGE),
                    );
            }
        } else if r.height() > 65. {
            let size = if r.height() > 108. { 26. } else { 16. };
            self.assets.icon(p, "video", r.center(), size, MUTED);
        }
    }
}
