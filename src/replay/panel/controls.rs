use super::*;

impl Replay {
    pub(super) fn pause(&mut self) {
        self.follow = false;
        self.playing = false;
    }

    fn seek(&mut self, time: f64, (start, end): (f64, f64)) {
        self.pause();
        self.time = time.clamp(start, end);
    }

    fn toggle(&mut self, (start, end): (f64, f64)) {
        if self.playing || self.follow {
            self.pause();
        } else {
            if self.time >= end {
                self.time = start;
            }
            self.playing = true;
        }
    }

    fn step(&mut self, forward: bool) {
        let Some(c) = self.current() else { return };
        let idx = if forward {
            c.frames.partition_point(|f| f.t <= self.time)
        } else {
            c.frames
                .partition_point(|f| f.t < self.time)
                .saturating_sub(1)
        };
        if let Some(frame) = c.frames.get(idx) {
            self.time = frame.t;
            self.pause();
        }
    }

    pub(super) fn jump_round(&mut self, i: usize) {
        if let Some((start, end)) = self.bounds()
            && let Some(r) = self.current().and_then(|c| c.rallies.get(i))
        {
            self.time = r.start.clamp(start, end);
            self.last = None;
            self.follow = false;
            self.playing = true;
        }
    }

    fn keys(&mut self, ui: &Ui, bounds: (f64, f64)) {
        use egui::Key;
        if ui.memory(|m| m.any_popup_open() || m.focused().is_some()) {
            return;
        }
        let (key, shift) = ui.input(|i| {
            (
                [
                    Key::Space,
                    Key::Home,
                    Key::End,
                    Key::ArrowLeft,
                    Key::ArrowRight,
                ]
                .into_iter()
                .find(|&k| i.key_pressed(k)),
                i.modifiers.shift,
            )
        });
        match key {
            Some(Key::Space) => self.toggle(bounds),
            Some(Key::Home) => self.seek(bounds.0, bounds),
            Some(Key::End) => self.seek(bounds.1, bounds),
            Some(Key::ArrowLeft | Key::ArrowRight) => {
                let forward = key == Some(Key::ArrowRight);
                if shift {
                    self.step(forward);
                } else {
                    self.seek(self.time + if forward { 5000. } else { -5000. }, bounds);
                }
            }
            _ => {}
        }
    }

    fn timeline(&mut self, ui: &Ui, track: Rect, bounds: (f64, f64)) {
        let (start, end) = bounds;
        let x = |t: f64| {
            egui::remap_clamp(
                t,
                start..=end.max(start + 1.),
                track.left() as f64..=track.right() as f64,
            ) as f32
        };
        let response = ui
            .interact(
                track.expand(5.),
                ui.make_persistent_id("replay-seek"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let y = track.center().y;
        let p = ui.painter();
        let rounds = &self.current().unwrap().rallies;
        for r in rounds {
            let from = x(r.start);
            p.rect_filled(
                area(from, y - 10., (x(r.stop) - from).max(1.), 4.),
                1,
                white_overlay(86),
            );
        }
        let cursor = x(self.time);
        p.rect_filled(
            area(track.left(), y - 2., track.width(), 4.),
            2,
            white_overlay(46),
        );
        p.rect_filled(
            area(track.left(), y - 2., cursor - track.left(), 4.),
            2,
            ORANGE,
        );
        p.circle_filled(
            egui::pos2(cursor, y),
            if response.hovered() || response.dragged() {
                8.
            } else {
                6.
            },
            WARM,
        );
        if let Some(pos) = response
            .interact_pointer_pos()
            .or_else(|| response.hover_pos())
        {
            let t =
                egui::remap_clamp(pos.x, track.x_range(), 0.0..=1.) as f64 * (end - start) + start;
            let name = rounds
                .iter()
                .position(|r| (r.start..=r.stop).contains(&t))
                .map_or_else(String::new, |i| format!("  ·  Round {}", i + 1));
            if response.clicked() || response.dragged() {
                self.seek(t, bounds);
            }
            response.on_hover_text_at_pointer(format!("{}{name}", clock(t - start)));
        }
    }

    pub(super) fn transport(
        &mut self,
        ui: &mut Ui,
        assets: &Assets,
        r: Rect,
        bounds: (f64, f64),
        now: f64,
    ) {
        self.keys(ui, bounds);
        let (start, end) = bounds;
        let y = r.bottom() - 18.;
        self.timeline(
            ui,
            area(r.left() + 6., y - 54., r.width() - 12., 20.),
            bounds,
        );
        let running = self.playing || self.follow;
        let mut x = r.left();
        let mut slot = |width| {
            let a = area(x, y - 18., width, 36.);
            x += width + 6.;
            a
        };
        if Control::new(if running { "Pause" } else { "Play" })
            .icon(if running { "pause" } else { "play" })
            .size(14.)
            .kind(Kind::Primary)
            .tip("Play or pause (Space)")
            .draw(ui, assets, slot(100.), "playback")
        {
            self.toggle(bounds);
        }
        for (s, forward, tip) in [
            ("‹", false, "Previous sample (Shift + Left)"),
            ("›", true, "Next sample (Shift + Right)"),
        ] {
            if Control::new(s)
                .size(21.)
                .tip(tip)
                .draw(ui, assets, slot(36.), s)
            {
                self.step(forward);
            }
        }
        let speed = slot(72.);
        ui.scope_builder(egui::UiBuilder::new().max_rect(speed), |ui| {
            ui.spacing_mut().interact_size.y = 36.;
            egui::ComboBox::from_id_salt("replay-rate")
                .width(72.)
                .selected_text(format!("{}×", self.rate))
                .show_ui(ui, |ui| {
                    for rate in [0.25, 0.5, 1., 1.5, 2.] {
                        ui.selectable_value(&mut self.rate, rate, format!("{rate}×"));
                    }
                });
        });
        let time = slot(164.);
        ui.painter().text(
            time.left_center() + vec2(8., 0.),
            LEFT,
            format!("{}  /  {}", clock(self.time - start), seconds(end - start)),
            bold(14.),
            WHITE,
        );
        if matches!(self.source, Some(Source::Live(_))) {
            if Control::new(if self.follow { "Live" } else { "Back to live" })
                .selected(self.follow)
                .size(14.)
                .enabled(self.live_id(now).is_some())
                .draw(
                    ui,
                    assets,
                    centered(r.right_bottom() - vec2(58., 18.), 116., 36.),
                    "replay-live",
                )
            {
                self.go_live(now);
            }
            return;
        }
        let rounds = &self.current().unwrap().rallies;
        if rounds.is_empty() {
            return;
        }
        let current = rounds
            .iter()
            .position(|r| (r.start..=r.stop).contains(&self.time));
        let next = rounds.partition_point(|r| r.start <= self.time);
        let prev = current.unwrap_or(next).checked_sub(1);
        let mut label = format!("{} rounds", rounds.len());
        if let Some(i) = current {
            label = format!("Round {} / {}", i + 1, rounds.len());
        }
        let sx = r.right() - 272.;
        if time.right() + 112. < sx {
            ui.painter()
                .text(egui::pos2(sx - 14., y), RIGHT, label, regular(14.), LIGHT);
        }
        for (j, id, s, idx) in [
            (0, "previous-round", "‹  Prev round", prev),
            (
                1,
                "next-round",
                "Next round  ›",
                (next < rounds.len()).then_some(next),
            ),
        ] {
            if Control::new(s).size(14.).enabled(idx.is_some()).draw(
                ui,
                assets,
                area(sx + 139. * j as f32, y - 18., 133., 36.),
                id,
            ) && let Some(i) = idx
            {
                self.jump_round(i);
            }
        }
    }
}
