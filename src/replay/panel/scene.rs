use super::*;

fn label(ui: &Ui, r: Rect, text: String, size: f32, ink: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text, bold(size), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width().max(0.));
    let g = ui.painter().layout_job(job);
    ui.painter_at(r)
        .galley(r.left_center() - vec2(0., g.size().y * 0.5), g, ink);
}

impl Clip {
    // All tiles share one instant. A camera that joined late, dropped out or
    // stopped sending must leave a gap rather than freeze on its nearest pose.
    pub(super) fn sample_at(&self, t: f64) -> Option<usize> {
        let i = self.frames.partition_point(|f| f.t <= t).saturating_sub(1);
        let f = self.frames.get(i)?;
        (t >= f.t - 40. && t - f.t <= 180.).then_some(i)
    }
}

impl Replay {
    fn title(&self) -> String {
        if matches!(self.source, Some(Source::Live(_))) {
            return if self.follow {
                "Live · Last 30 seconds"
            } else {
                "Recent play · Last 30 seconds"
            }
            .into();
        }
        if let Some(path) = &self.recording {
            if let Some(e) = self.panel.entries.iter().find(|e| e.path == *path) {
                let name = e
                    .title
                    .strip_prefix(&e.date)
                    .and_then(|s| s.strip_prefix(" - "))
                    .unwrap_or(&e.title);
                if e.time.is_empty() {
                    return name.to_owned();
                }
                return format!("{}  ·  {}  ·  {}", e.date, e.time, name);
            }
            return path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into();
        }
        self.current().map_or_else(
            || "3D replay".into(),
            |c| {
                if c.angle_group.is_some()
                    && let Some((name, _)) = c.name.rsplit_once('·')
                {
                    name.trim().into()
                } else {
                    c.name.clone()
                }
            },
        )
    }

    pub(super) fn header(&mut self, ui: &Ui, assets: &Assets, r: Rect, compact: bool) {
        let mut x = r.left();
        let top = r.top();
        if compact {
            for (rounds, text, w) in [(false, "Sessions", 97.), (true, "Rounds", 82.)] {
                if Control::new(text)
                    .size(14.)
                    .enabled(!rounds || self.current().is_some_and(|c| !c.rallies.is_empty()))
                    .draw(ui, assets, area(x, top, w, 34.), text)
                {
                    self.panel.drawer = true;
                    self.panel.rounds = rounds;
                }
                x += w + 6.;
            }
            x += 6.;
        }
        let mut right = r.right();
        if let Some(selected) = self.current() {
            let has_room = if self.panel.compare {
                self.angles()
                    .into_iter()
                    .filter_map(|s| self.clip(s))
                    .any(|c| c.individual() && c.room.is_some())
            } else {
                selected.room.is_some()
            };
            for (name, w, tip) in [
                ("Reset view", 104., "Reset zoom and rotation"),
                (
                    "Office",
                    75.,
                    "Show the office when the camera position is known",
                ),
                ("Top", 58., "Look down from above"),
                ("Front", 67., "Face the play area"),
            ] {
                right -= w;
                if Control::new(name)
                    .kind(Kind::Plain)
                    .size(14.)
                    .tip(tip)
                    .enabled(name != "Office" || has_room)
                    .selected(name == "Office" && has_room && self.graphics.office)
                    .draw(ui, assets, area(right, top, w, 34.), name)
                {
                    match name {
                        "Top" => {
                            self.orbit = Orbit {
                                yaw: 0.,
                                pitch: 1.55,
                                zoom: 0.68,
                            }
                        }
                        "Front" => {
                            self.orbit = Orbit {
                                yaw: 0.,
                                ..Orbit::default()
                            }
                        }
                        "Office" => self.graphics.office = !self.graphics.office,
                        _ => self.orbit = Orbit::default(),
                    }
                }
                right -= 5.;
            }
        }
        let title = self.title();
        let bounds = area(x, top, (right - x - 6.).max(1.), 34.);
        label(
            ui,
            bounds,
            title.clone(),
            if compact { 15. } else { 18. },
            WHITE,
        );
        ui.interact(
            bounds,
            ui.make_persistent_id("session-title"),
            Sense::hover(),
        )
        .on_hover_text(title);
    }

    fn chooser(&mut self, ui: &mut Ui, assets: &Assets, r: Rect, angles: &[Source], multi: bool) {
        let mut x = r.left();
        if multi {
            if Control::new("Compare").size(14.).selected(self.panel.compare)
                .tip("Show every individual 3D angle at the same time. Drag to rotate them together.")
                .draw(ui,assets,area(x,r.top(),102.,34.),"compare"){
                self.panel.compare=true;
            }
            x += 110.;
        }
        let mut choice = None;
        let width = (r.right() - x + 6.) / angles.len().max(1) as f32 - 6.;
        if width < 92. {
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(area(x, r.top(), 200., 34.)),
                |ui| {
                    ui.spacing_mut().interact_size.y = 34.;
                    let name = if self.panel.compare {
                        "Choose one angle"
                    } else {
                        self.current().unwrap().short_name()
                    };
                    egui::ComboBox::from_id_salt("more-angles")
                        .width(200.)
                        .selected_text(name)
                        .show_ui(ui, |ui| {
                            for &s in angles {
                                if ui
                                    .selectable_label(
                                        !self.panel.compare && Some(s) == self.source,
                                        self.clip(s).unwrap().short_name(),
                                    )
                                    .clicked()
                                {
                                    choice = Some(s);
                                }
                            }
                        });
                },
            );
        } else {
            let w = width.min(108.);
            for (i, &s) in angles.iter().enumerate() {
                let c = self.clip(s).unwrap();
                let full = c.short_name();
                let name = if full.chars().count() > 10 {
                    format!("{}…", full.chars().take(9).collect::<String>())
                } else {
                    full.to_owned()
                };
                let tip = if c.estimated {
                    "One scene from the recorded cameras. The camera positions are estimated from ball motion."
                } else if c.fused {
                    "Calibrated 3D room"
                } else if c.composite {
                    "Combined view saved by the original recorder"
                } else {
                    &c.name
                };
                if Control::new(&name)
                    .size(14.)
                    .selected(!self.panel.compare && self.source == Some(s))
                    .tip(tip)
                    .draw(ui, assets, area(x, r.top(), w, 34.), &format!("angle-{i}"))
                {
                    choice = Some(s);
                }
                x += w + 6.;
            }
        }
        if let Some(s) = choice {
            self.select(Some(s));
        }
    }

    fn describe(&self, ui: &Ui, r: Rect, angles: &[Source], cameras: &[Source]) {
        let c = self.current().unwrap();
        let n = cameras.len();
        let has_room = angles.iter().any(|&s| self.clip(s).unwrap().fused);
        let live = matches!(self.source, Some(Source::Live(_)));
        let room = if angles.iter().any(|&s| self.clip(s).unwrap().estimated) {
            "Select Combined for one estimated room"
        } else if has_room {
            "Select Combined for the calibrated room"
        } else if angles.iter().any(|&s| self.clip(s).unwrap().composite) {
            "Combined is the original saved view"
        } else if live {
            "Calibrate the room to combine cameras"
        } else {
            "No room calibration in this session"
        };
        let frame = c.sample_at(self.time).map(|i| &c.frames[i]);
        let text = if self.panel.compare {
            let fresh = cameras
                .iter()
                .filter(|&&s| self.clip(s).unwrap().sample_at(self.time).is_some())
                .count();
            format!("{fresh} of {n} cameras available  ·  Separate 3D views  ·  {room}")
        } else if c.fused {
            if let Some(f) = frame {
                let active = f.views.active().count();
                let ball = f.views.ball().count();
                let paired = f.views.paired;
                let people = f.players.len();
                let label = if c.estimated {
                    "Estimated room"
                } else {
                    "Calibrated room"
                };
                format!(
                    "{label}  ·  {active}/{n} cameras active  ·  Ball views {ball}  ·  Players with 2+ views {paired}/{people}"
                )
            } else if c.estimated
                && let Some(first) = c.frames.front()
                && self.time < first.t
                && let Some((start, _)) = self.bounds()
            {
                format!(
                    "Combined starts at {}  ·  Select Compare to see earlier angles",
                    seconds(first.t - start)
                )
            } else if c.estimated {
                "Estimated room unavailable here  ·  Choose a round or select Compare".into()
            } else {
                "No room data at this time".into()
            }
        } else if c.composite {
            "Original combined view  ·  Individual camera contributions weren’t saved".into()
        } else if n > 1 {
            format!(
                "{} only  ·  {n} cameras in this session  ·  {room}",
                c.short_name()
            )
        } else {
            format!("{} only  ·  Single camera", c.short_name())
        };
        let mut content = r;
        if self.panel.compare
            && let Some((i, round)) = c
                .rallies
                .iter()
                .enumerate()
                .find(|(_, round)| (round.start..=round.stop).contains(&self.time))
        {
            let s = format!("Round {}  ·  {}", i + 1, round.score_at(self.time));
            let tag = ui
                .painter()
                .text(r.right_center(), RIGHT, s, bold(14.), WARM);
            content.max.x = tag.left() - 10.;
        }
        label(ui, content, text, 13., LIGHT);
        let details = ui.interact(
            r,
            ui.make_persistent_id("replay-contributors"),
            Sense::hover(),
        );
        details.on_hover_ui(|ui| {
            if c.fused && !self.panel.compare && let Some(f) = frame {
                f.view_details(ui, |id| {
                    cameras.iter().filter_map(|&s| self.clip(s))
                        .find(|c| c.camera_ids.contains(&id))
                        .map_or_else(|| format!("Camera {id}"), |c| c.short_name().to_owned())
                }, c.estimated);
            } else if !has_room && !c.composite {
                ui.label("Use Calibrate room before recording to combine cameras in future sessions.");
            }
            ui.label("Changing the view has no effect on scoring. A touch can use fewer cameras than the 3D view.");
        });
    }

    pub(super) fn scene(&mut self, ui: &mut Ui, assets: &Assets, mut r: Rect) {
        let angles = self.angles();
        let cameras: Vec<_> = angles
            .iter()
            .copied()
            .filter(|&s| self.clip(s).unwrap().individual())
            .collect();
        if cameras.len() < 2 {
            self.panel.compare = false;
        }
        self.chooser(ui, assets, r, &angles, cameras.len() > 1);
        self.describe(
            ui,
            area(r.left(), r.top() + 35., r.width(), 32.),
            &angles,
            &cameras,
        );
        r.min.y += 68.;
        if !r.is_positive() {
            return;
        }
        let single = [self.source.unwrap()];
        let sources = if self.panel.compare {
            cameras.as_slice()
        } else {
            &single
        };
        let cols = (sources.len() as f32).sqrt().ceil() as usize;
        let rows = sources.len().div_ceil(cols);
        let gap = 5.;
        let w = (r.width() + gap) / cols as f32;
        let h = (r.height() + gap) / rows as f32;
        for (i, &s) in sources.iter().enumerate() {
            let tile = area(
                r.left() + (i % cols) as f32 * w,
                r.top() + (i / cols) as f32 * h,
                w - gap,
                h - gap,
            );
            let c = match s {
                Source::Live(id) => &self.frozen.as_ref().unwrap_or(&self.live)[&id],
                Source::Saved(i) => &self.archive.clips[i],
            };
            ui.scope_builder(
                egui::UiBuilder::new().id_salt(("tile", i)).max_rect(tile),
                |ui| {
                    ui.set_clip_rect(tile.intersect(ui.clip_rect()));
                    let p = ui.painter_at(tile);
                    if let Some(index) = c.sample_at(self.time) {
                        self.orbit.draw(
                            ui,
                            tile,
                            Some((c, index, self.time)),
                            &self.graphics,
                            self.panel.compare,
                        );
                    } else {
                        p.rect_filled(tile, 6, BG);
                        p.text(
                            tile.center(),
                            CENTER,
                            format!("{}  ·  No data at this time", c.short_name()),
                            regular(14.),
                            MUTED,
                        );
                    }
                },
            );
        }
    }
}
