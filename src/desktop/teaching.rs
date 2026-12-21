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
        let samples = &self.board.samples;
        let available = self.board.cameras.get(&0).is_some_and(|c| c.fresh(now));
        let on = samples.remaining.is_some();
        ui.horizontal(|ui| {
            header(ui, "Laptop image samples");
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
        ui.label("Save up to 16 random and 16 difficult moments, 15 images each. The full laptop view can include people. Get everyone’s permission first.");
        ui.weak("No phone images or audio. Stops after 15 minutes or when the laptop camera closes. Images stay here until you delete them. Limit of 128 bursts.");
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
                    .and_then(|_| std::process::Command::new(open).arg(path).spawn())
                    .err()
                    .map(|e| Err(format!("Could not open samples. {e}")));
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
        ui.separator();
        header(ui, "Offline tools");
        if let Some(file) = self.replay.review_video().and_then(|p| p.file_name()) {
            ui.label(format!(
                "Review the recording selected in Replay  ·  {}",
                file.to_string_lossy()
            ));
        } else {
            ui.label("Choose a video ZIP or laptop burst in Review. Tracking logs have no images.");
        }
        ui.horizontal_wrapped(|ui| {
            for (action, label, tip) in [
                ("review", "Review", "Label a local session"),
                (
                    "pilot",
                    "Pilot",
                    "Compare two independent passes to check timing",
                ),
                ("train", "Train", "Train a candidate on reviewed examples"),
                ("models", "Models", "Compare, enable or roll back a model"),
                ("vision", "Vision", "Work with laptop image samples"),
                ("replay", "Replay", "Run the offline replay experiment"),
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
                    let path = if action == "review" {
                        self.replay.review_video()
                    } else {
                        None
                    };
                    self.teaching_message = Some(
                        crate::learning::launch(action, path)
                            .map(|()| format!("{label} opened in a separate window.")),
                    );
                }
            }
        });
        if let Some(message) = &self.teaching_message {
            match message {
                Ok(text) => ui.colored_label(GREEN, text),
                Err(text) => ui.colored_label(WARM, text),
            };
        }
        ui.horizontal_wrapped(|ui| {
            header(ui, "Current referee");
            ui.label(&self.worker.model);
        });
        ui.weak(
            "Use Models to compare, activate or roll back. Restart Jonglage to apply a change.",
        );
    }
}
