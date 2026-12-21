use super::*;

impl Dashboard {
    pub(super) fn teaching_button(&mut self, ui: &Ui, rect: Rect) {
        let active = self.board.samples.remaining.is_some();
        if Control::new(if active { "Samples on" } else { "Teaching" })
            .size(15.)
            .icon(if active {
                "circle-dot"
            } else {
                "chart-no-axes-column"
            })
            .selected(active)
            .tip(if active {
                "Saving laptop image samples. Open Teaching to stop."
            } else {
                "Review recordings and manage local models"
            })
            .draw(ui, &self.assets, rect, "teaching")
        {
            self.dialog = Some(Dialog::Teaching);
            self.teaching_message = None;
        }
    }

    pub(super) fn teaching(&mut self, ui: &mut Ui, now: f64) {
        let header = |ui: &mut Ui, text: &str| {
            ui.label(egui::RichText::new(text).font(bold(17.)).color(WHITE));
        };
        header(ui, "Teach Team scoring");
        ui.label("Before play · Team, laptop camera, Record, then Video only.");
        ui.label("After play · Stop recording and open the saved ZIP in Review.");
        let selected = self.replay.review_video();
        if let Some(file) = selected.and_then(|p| p.file_name()) {
            ui.weak(format!("Review will open {}", file.to_string_lossy()));
        }
        let mut open = None;
        ui.horizontal_wrapped(|ui| {
            for (action, label, tip) in [
                (
                    "review",
                    "Review",
                    "Mark contacts in a recording or label a ball in an image",
                ),
                (
                    "pilot",
                    "Pilot",
                    "After two blind reviews, check how closely your timings agree",
                ),
                (
                    "train",
                    "Train",
                    "Compare models after Pilot passes and you have a separate validation session",
                ),
                (
                    "models",
                    "Models",
                    "Choose a model for comparison or restore the standard rules",
                ),
            ] {
                if Control::new(label)
                    .size(15.)
                    .kind(if action == "review" {
                        Kind::Primary
                    } else {
                        Kind::Normal
                    })
                    .tip(tip)
                    .button(ui, &self.assets, action)
                {
                    open = Some((
                        action,
                        label,
                        if action == "review" { selected } else { None },
                    ));
                }
            }
            if selected.is_some()
                && Control::new("Choose file")
                    .size(15.)
                    .button(ui, &self.assets, "choose-review")
            {
                open = Some(("review", "Review", None));
            }
        });
        ui.collapsing("How to teach your first round", |ui| {
            ui.label("1. Choose a new Team ZIP. Give the play session an ID and choose Train. Reuse that ID for all files from the same session.");
            ui.label("2. Pause with Space and step with A/D. Pick a player with 1–9. Mark the opening lift with L, touches with K and the floor with F. The lift scores zero.");
            ui.label("3. In each clip, press V once if every contact is visible in the laptop view. Press Enter to confirm. Press S, check for timed clips and select Seal this review. Choose Finish to keep the calls hidden.");
            ui.label("4. Review the same ZIP later as pass 2. Run Pilot to check your timing. After it passes, review a separate session for Validation. Reserve two more as Test before training for live use.");
        });
        ui.horizontal_wrapped(|ui| {
            header(ui, "Current referee");
            ui.label(&self.worker.model);
            ui.weak("Restart after changing models.");
        });
        if let Some(message) = &self.teaching_message {
            match message {
                Ok(text) => ui.colored_label(GREEN, text),
                Err(text) => ui.colored_label(WARM, text),
            };
        }
        ui.separator();
        let samples = &self.board.samples;
        let available = self.board.cameras.get(&0).is_some_and(|c| c.fresh(now));
        let on = samples.remaining.is_some();
        ui.horizontal(|ui| {
            header(ui, "Laptop image samples · optional");
            if let Some(left) = samples.remaining {
                ui.colored_label(
                    WARM,
                    format!("On  ·  {} left", view::clock(left.as_secs_f64() * 1000.)),
                );
            } else if samples.saving {
                ui.weak("Finishing save…");
            } else {
                ui.weak("Off");
            }
        });
        ui.label("Only for Vision. Ask everyone before saving the full laptop view. No audio or phone images.");
        ui.weak("Up to 16 random and 16 difficult bursts of 15 images. Stops after 15 minutes or camera closure. Keep up to 128 bursts until deletion.");
        ui.horizontal_wrapped(|ui| {
            if Control::new(if on {
                "Stop sampling"
            } else {
                "Allow image samples"
            })
            .icon(if on { "circle-stop" } else { "circle-dot" })
            .kind(if on { Kind::Selected } else { Kind::Normal })
            .enabled(on || (available && !samples.saving))
            .size(15.)
            .button(ui, &self.assets, "sample-consent")
            {
                self.worker.live.lock().unwrap().set_sampling(!on);
            }
            if Control::new("Open samples")
                .size(15.)
                .button(ui, &self.assets, "samples-folder")
            {
                let path = sampling::directory();
                let open = if cfg!(windows) {
                    "explorer.exe"
                } else {
                    "xdg-open"
                };
                self.teaching_message = fs::create_dir_all(&path)
                    .and_then(|_| {
                        crate::learning::independent_process(open.as_ref())
                            .arg(path)
                            .spawn()
                    })
                    .err()
                    .map(|e| Err(format!("Could not open samples. {e}")));
            }
            for (action, label, tip) in [
                (
                    "vision",
                    "Vision",
                    "Compare ball detectors after marking laptop images in Review",
                ),
                (
                    "replay",
                    "Replay",
                    "Compare estimates for missing ball positions in reviewed sessions",
                ),
            ] {
                if Control::new(label)
                    .size(15.)
                    .tip(tip)
                    .button(ui, &self.assets, action)
                {
                    open = Some((action, label, None));
                }
            }
        });
        if let Some(error) = &samples.error {
            ui.colored_label(WARM, error);
        }
        if on || samples.saving || samples.random + samples.hard + samples.dropped > 0 {
            ui.label(format!(
                "Saved this session  ·  {} random  ·  {} difficult  ·  {} skipped",
                samples.random, samples.hard, samples.dropped
            ));
        } else if !available {
            ui.weak("Start the laptop camera to allow samples.");
        }
        ui.weak("Vision tests ball detection. Replay tests gaps in tracking. Neither changes live scores.");
        if let Some((action, label, path)) = open {
            self.teaching_message = Some(
                crate::learning::launch(action, path)
                    .map(|()| format!("{label} opened in a separate window.")),
            );
        }
    }
}
