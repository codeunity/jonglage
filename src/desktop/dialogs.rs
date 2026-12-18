use super::*;

impl Dashboard {
    pub(super) fn refresh_devices(&mut self) {
        match capture::devices() {
            Ok(names) => self.devices = names,
            Err(e) => self.message = Some(e),
        }
    }
    pub(super) fn dialogs(&mut self, ctx: &egui::Context, now: f64) {
        let Some(dialog) = self.dialog else {
            return;
        };
        let (icon, title, width): (&str, &str, f32) = match dialog {
            Dialog::Cameras => ("video", "Camera setup", 634.),
            Dialog::Pair => ("smartphone", "Add phone camera", 394.),
            Dialog::Help => ("circle-help", "How to play", 456.),
            Dialog::History => ("history", "Rounds & decisions", 570.),
            Dialog::Audio => ("audio-lines", "Game sounds", 500.),
            Dialog::Device => ("video", "Laptop camera", 412.),
            Dialog::Replay => ("box", "3D view & replay", 1380.),
            Dialog::Camera(id) => (
                "video",
                self.board
                    .cameras
                    .get(&id)
                    .map_or("Disconnected", |c| c.name.as_str()),
                680.,
            ),
        };
        let title = title.to_owned();
        let screen = ctx.screen_rect();
        let replay = dialog == Dialog::Replay;
        let width = width.min(screen.width() - if replay { 78. } else { 100. });
        let height = (screen.height() - if replay { 120. } else { 140. }).max(250.);
        let frame = egui::Frame::new()
            .fill(TILE)
            .stroke(Stroke::new(1_f32, LINE))
            .corner_radius(18)
            .inner_margin(24);
        let modal = egui::Modal::new(egui::Id::new(("panel", &title)))
            .frame(frame)
            .backdrop_color(Color::from_black_alpha(174));
        let result = modal.show(ctx, |ui| {
            ui.set_width(width);
            // egui remembers a floating area's previous size. Let a larger
            // viewport expand again after a resize or the first sizing pass.
            ui.set_max_height(height + 49.);
            let (header, _) = ui.allocate_exact_size(vec2(width, 34.), egui::Sense::hover());
            self.assets.icon(
                ui.painter(),
                icon,
                header.left_center() + vec2(12., 0.),
                24.,
                ORANGE,
            );
            ui.painter().text(
                header.left_center() + vec2(37., 0.),
                LEFT,
                title,
                bold(22.),
                WHITE,
            );
            let close = Control::new("")
                .kind(Kind::Plain)
                .icon("x")
                .tip("Close (Esc)")
                .draw(
                    ui,
                    &self.assets,
                    centered(header.right_center() - vec2(15., 0.), 34., 34.),
                    "close",
                );
            if replay && Control::new(if self.settings.auto_tracking {
                "Auto-save tracking · On"
            } else {
                "Auto-save tracking · Off"
            })
                .size(14.)
                .icon("circle-dot")
                .selected(self.settings.auto_tracking)
                .tip("Save ball positions, player poses and calls on this laptop while cameras run. No video. New file every 15 minutes until disabled.")
                .draw(ui, &self.assets, centered(header.right_center() - vec2(165., 0.), 230., 36.), "auto-tracking")
            {
                self.settings.auto_tracking = !self.settings.auto_tracking;
            }
            ui.add_space(5.);
            if dialog == Dialog::Cameras {
                let (r, _) =
                    ui.allocate_exact_size(vec2(width, height.min(630.)), egui::Sense::hover());
                self.cameras(ui, r, now);
            } else if dialog == Dialog::Replay {
                ui.allocate_ui(vec2(width, height), |ui| {
                    ui.set_height(height);
                    self.replay.show(ui, now, &self.assets);
                });
            } else {
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match dialog {
                        Dialog::Pair => self.pair(ui, ctx),
                        Dialog::Audio => self.audio(ui, now),
                        Dialog::Device => self.device(ui),
                        Dialog::Help => self.help(ui),
                        Dialog::History => self.history(ui),
                        Dialog::Camera(id) => self.camera_details(ui, id, now),
                        Dialog::Replay | Dialog::Cameras => unreachable!(),
                    });
            }
            close
        });
        if self.dialog == Some(dialog) && (result.inner || result.should_close()) {
            self.dialog = None;
        }
    }

    fn pair(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if let Some(url) = &self.server.pairing.url {
            ui.label("Scan once in Chrome on the same Wi-Fi.");
            if self.qr.is_none()
                && let Ok(code) = qrcode::QrCode::new(url)
            {
                let size = code.width() + 8;
                let mut pixels = vec![Color::WHITE; size * size];
                for (i, c) in code.to_colors().iter().enumerate() {
                    if *c == qrcode::Color::Dark {
                        pixels[(i / code.width() + 4) * size + i % code.width() + 4] = Color::BLACK;
                    }
                }
                self.qr = Some(ctx.load_texture(
                    "invitation",
                    egui::ColorImage {
                        size: [size, size],
                        pixels,
                    },
                    egui::TextureOptions::NEAREST,
                ));
            }
            if let Some(tex) = &self.qr {
                let width = tex.size_vec2().x;
                ui.vertical_centered(|ui| {
                    ui.image((tex.id(), Vec2::splat(width * (250. / width).floor())));
                });
            }
            ui.monospace(url.split('#').next().unwrap_or_default());
            ui.label("After pairing, bookmark the page or add it to your home screen. Reopen it and tap Start camera next time.");
            ui.weak(
                "Keep the laptop at the same Wi-Fi address. The invitation expires on restart.",
            );
        } else {
            ui.label(
                self.phone_error
                    .as_deref()
                    .unwrap_or("Phone server is offline."),
            );
        }
    }

    fn audio(&mut self, ui: &mut Ui, now: f64) {
        let muted = self.settings.muted;
        ui.horizontal(|ui| {
            if Control::new(if muted { "Unmute" } else { "Mute" })
                .icon(if muted { "volume-x" } else { "volume-2" })
                .kind(if muted { Kind::Muted } else { Kind::Normal })
                .button(ui, &self.assets, "mute")
            {
                self.settings.muted = !muted;
            }
            if Control::new("Test score")
                .size(15.)
                .icon("play")
                .kind(Kind::Primary)
                .button(ui, &self.assets, "test-score")
            {
                self.sound.count(7);
            }
        });
        self.speakers.refresh();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Output device").font(bold(17.)));
            if let Some(status) = self.speakers.status(&self.settings.speaker) {
                ui.weak(status);
            }
        });
        let label = if self.settings.speaker.is_empty() {
            "Windows default"
        } else {
            &self.settings.speaker
        };
        egui::ComboBox::from_id_salt("speaker")
            .width(ui.available_width())
            .truncate()
            .selected_text(label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.settings.speaker, String::new(), "Windows default");
                for device in self.speakers.names() {
                    ui.selectable_value(&mut self.settings.speaker, device.clone(), device);
                }
            });
        ui.separator();
        for (name, selected, options) in [
            ("Hand", &mut self.settings.hand, &HAND[..]),
            ("Groin", &mut self.settings.groin, &GROIN[..]),
        ] {
            ui.label(egui::RichText::new(name).font(bold(17.)));
            ui.horizontal_wrapped(|ui| {
                for &(key, title) in options {
                    if Control::new(title)
                        .size(15.)
                        .selected(selected == key)
                        .button(ui, &self.assets, key)
                    {
                        *selected = key.to_owned();
                        self.sound.preview(if key == "random" {
                            GROIN[1 + (now as usize % 4)].0
                        } else {
                            key
                        });
                    }
                }
            });
        }
        ui.label(egui::RichText::new("Other reactions").font(bold(17.)));
        ui.horizontal_wrapped(|ui| {
            for (key, title) in [("floor", "Floor"), ("ceiling", "Ceiling"), ("face", "Face")] {
                if Control::new(title)
                    .icon("play")
                    .size(15.)
                    .button(ui, &self.assets, key)
                {
                    self.sound.preview(key);
                }
            }
        });
        ui.weak("Choices save automatically. Previews play even when muted.");
        if let Some(error) = self.sound.error() {
            ui.colored_label(WARM, error);
        }
    }
    fn device(&mut self, ui: &mut Ui) {
        let running = self.board.cameras.contains_key(&0);
        if running {
            ui.label("Stop the laptop camera to switch inputs.");
        }
        let name = &self.settings.video_device;
        egui::ComboBox::from_id_salt("input")
            .width(ui.available_width())
            .truncate()
            .selected_text(if name.is_empty() {
                "First available"
            } else {
                name
            })
            .show_ui(ui, |ui| {
                ui.add_enabled_ui(!running, |ui| {
                    ui.selectable_value(
                        &mut self.settings.video_device,
                        String::new(),
                        "First available",
                    );
                    for name in &self.devices {
                        ui.selectable_value(&mut self.settings.video_device, name.clone(), name);
                    }
                });
            });
        if self.devices.is_empty() {
            ui.weak("No cameras found. Check your connection and FFmpeg.");
        }
        if Control::new("Refresh devices")
            .icon("video")
            .button(ui, &self.assets, "refresh")
        {
            self.refresh_devices();
        }
    }

    fn help(&mut self, ui: &mut Ui) {
        for (title, tip) in [
            (
                "Set up your cameras",
                "Keep the ball, feet and hands in view. Place a second phone at a side angle. Reuse its bookmark on the same Wi-Fi.",
            ),
            (
                "Play a round",
                "Team counts touches by different players. Solo counts every legal touch. A drop, a hand or three seconds without ball motion ends the round.",
            ),
            (
                "Correct the score",
                "Use + and − to adjust. Press F for floor, H for hand or R to end the round. Undo reset restores the last round until the next point.",
            ),
            (
                "During play",
                "Space pauses or resumes. M toggles sound. F11 switches fullscreen on or off. Select a camera for timing details.",
            ),
            (
                "Review a session",
                "Replay keeps the last 30 seconds. Auto-save tracking is on by default and saves sessions locally without video. Turn it off in Replay. Drag a ZIP or tracking log onto the app to play it.",
            ),
        ] {
            ui.label(egui::RichText::new(title).font(bold(17.)).color(WHITE));
            ui.label(tip);
        }
    }
    fn history(&mut self, ui: &mut Ui) {
        let (history, log) = {
            let s = self.worker.live.lock().unwrap();
            (s.game.history.clone(), s.log.clone())
        };
        ui.label("Completed rounds, newest first");
        if history.is_empty() {
            ui.weak("No completed rounds yet.");
        }
        ui.horizontal_wrapped(|ui| {
            for score in history.iter().rev() {
                ui.label(
                    egui::RichText::new(score.to_string())
                        .font(bold(19.))
                        .color(WARM),
                );
                ui.separator();
            }
        });
        ui.separator();
        ui.label("Decisions and camera timing are saved automatically on this laptop.");
        ui.monospace(home().display().to_string());
        if Control::new("Open folder")
            .icon("chevron-right")
            .size(15.)
            .button(ui, &self.assets, "folder")
        {
            let result = fs::create_dir_all(home()).and_then(|_| {
                std::process::Command::new("explorer.exe")
                    .arg(home())
                    .spawn()
            });
            if let Err(e) = result {
                self.message = Some(e.to_string());
            }
        }
        for c in &log {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.monospace(format!("{:>2}  {:<10}  {} views", c.score, c.kind, c.views));
                ui.label(c.evidence);
            });
        }
    }

    fn camera_details(&self, ui: &mut Ui, id: u32, now: f64) {
        let Some(cam) = self.board.cameras.get(&id) else {
            ui.label("This camera disconnected.");
            return;
        };
        let height = (ui.ctx().screen_rect().height() * 0.32).clamp(145., 372.);
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        self.preview(ui.painter(), id, rect, now);
        outline(ui.painter(), rect, 10, LINE);
        let fresh = cam.fresh(now);
        let warning = cam.warning(now);
        let detail = if !fresh {
            "Waiting for frames".into()
        } else if !cam.pose_state.is_empty() {
            cam.pose_state.clone()
        } else if now - cam.pose > 1500. {
            "No recent player scans".into()
        } else {
            format!("{} players", cam.players)
        };
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(if fresh { GREEN } else { WARM }, cam.transport());
            if fresh {
                ui.label(format!("{:.0} fps", cam.fps));
            }
            ui.label(detail);
            if let Some(text) = warning {
                ui.colored_label(WARM, text);
            }
        });
        if !fresh {
            return;
        }
        let t = &cam.timing;
        let ms = |v: Option<f64>| {
            v.map_or_else(
                || "—".into(),
                |x| {
                    if x < 10. {
                        format!("{x:.1} ms")
                    } else {
                        format!("{x:.0} ms")
                    }
                },
            )
        };
        let mut stats = vec![
            ("Frame age", ms(Some(t.age))),
            ("95th percentile", ms(t.p95.map(f64::from))),
            ("Rust queue", ms(Some(t.queued))),
            ("Ball detector", ms(t.detect)),
            ("Player scan", ms(t.poses.filter(|&v| v > 0.))),
            ("Player rate", format!("{:.1} fps", t.pose_fps)),
        ];
        if !cam.remote.is_empty() {
            stats.insert(3, ("On phone", ms(t.before_send)));
            stats.insert(4, ("Estimated transit", ms(t.transit)));
            stats.insert(5, ("Control RTT", ms(t.rtt)));
        }
        let width = (ui.available_width() - ui.spacing().item_spacing.x * 2.) / 3.;
        for row in stats.chunks(3) {
            ui.horizontal(|ui| {
                for (title, value) in row {
                    let (r, _) = ui.allocate_exact_size(vec2(width, 57.), egui::Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(r, 9, BG);
                    p.text(
                        r.left_top() + vec2(13., 16.),
                        LEFT,
                        title,
                        regular(14.),
                        MUTED,
                    );
                    p.text(
                        r.left_bottom() + vec2(13., -18.),
                        LEFT,
                        value,
                        bold(19.),
                        if *title == "Frame age" { WARM } else { WHITE },
                    );
                }
            });
        }
        let note = if cam.remote.is_empty() {
            "Frame age starts when FFmpeg delivers the image. Camera buffering before that is excluded."
        } else {
            match t.exposure_stamp {
                Some(true) => "Frame age starts at capture. Phone time includes the ball detector.",
                Some(false) => {
                    "This phone reports from the video callback. Frame age and phone time exclude earlier camera buffering."
                }
                None => "This sender has no capture breakdown. Reload the phone page to update it.",
            }
        };
        ui.colored_label(MUTED, note);
        ui.colored_label(MUTED,"Frame age ends at the referee. The 95th percentile covers the last five seconds. A touch can wait longer for other cameras.");
        if !cam.remote.is_empty() {
            ui.colored_label(MUTED,"Transit depends on clock sync. Control RTT is a full WebSocket round trip, even when tracking uses QUIC.");
        }
    }
}
