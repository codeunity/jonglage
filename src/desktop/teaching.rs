use super::*;
use crate::quick::{Feedback, Round};

pub(super) struct Quick {
    root: PathBuf,
    feedback: Result<Feedback, String>,
    draft: Option<(u64, u32)>,
    video: Option<PathBuf>,
    advanced: bool,
}

impl Quick {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            feedback: Feedback::load(&root),
            root,
            draft: None,
            video: None,
            advanced: false,
        }
    }

    pub(super) fn actual(&self, id: u64) -> Option<u32> {
        self.feedback.as_ref().ok()?.actual(id)
    }
}

impl Dashboard {
    pub(super) fn open_teaching(&mut self) {
        self.quick.video = if self.dialog == Some(Dialog::Replay) {
            self.replay.review_video().map(ToOwned::to_owned)
        } else {
            None
        };
        self.quick.draft = None;
        self.quick.advanced = false;
        self.dialog = Some(Dialog::Teaching);
        self.teaching_message = None;
    }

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
                "Check the last Team score or watch a short clip"
            })
            .draw(ui, &self.assets, rect, "teaching")
        {
            self.open_teaching();
        }
    }

    fn check_score(&mut self, ui: &mut Ui, round: Round) {
        let saved = self.quick.actual(round.id);
        let Ok(feedback) = &mut self.quick.feedback else {
            return;
        };
        let draft = &mut self.quick.draft;
        // A new round can finish with the panel open. Never carry the
        // previous correction into a different round or reuse its click.
        if draft.is_some_and(|(id, _)| id != round.id) {
            *draft = None;
        }
        let root = &self.quick.root;
        if let Some(actual) = saved
            && draft.is_none()
        {
            ui.label(
                egui::RichText::new(format!(
                    "Saved · {actual} {}",
                    if actual == 1 { "point" } else { "points" }
                ))
                .font(bold(20.))
                .color(GREEN),
            );
            let total = feedback.len();
            ui.label(format!(
                "Jonglage compared four ways of counting passes across {total} {} on this laptop.",
                if total == 1 { "round" } else { "rounds" }
            ));
            if let Some(estimate) = feedback.estimate(round) {
                ui.label(format!(
                    "Earlier checks suggest {estimate} for this round. The referee counted {}.",
                    round.score
                ));
            }
            ui.weak("Keep playing. Your score history and live referee stay unchanged.");
            ui.horizontal(|ui| {
                if Control::new("Done")
                    .kind(Kind::Primary)
                    .button(ui, &self.assets, "done")
                {
                    self.dialog = None;
                }
                if Control::new("Edit").button(ui, &self.assets, "edit") {
                    *draft = Some((round.id, actual));
                }
                if Control::new("Remove answer").kind(Kind::Plain).button(
                    ui,
                    &self.assets,
                    "forget",
                ) {
                    self.teaching_message = feedback.forget(root, round.id).err().map(Err);
                }
            });
            return;
        }
        ui.heading("Was the last score right?");
        ui.label(format!(
            "Jonglage counted {}. Adjust the total if needed.",
            round.score
        ));
        let (_, score) = draft.get_or_insert((round.id, saved.unwrap_or(round.score)));
        let (row, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 58.), egui::Sense::hover());
        let y = row.center().y;
        let x = row.left();
        if Control::new("−")
            .size(24.)
            .tip("One fewer point")
            .enabled(*score > 0)
            .draw(
                ui,
                &self.assets,
                centered(pos2(x + 24., y), 48., 48.),
                "less",
            )
        {
            *score = score.saturating_sub(1);
        }
        if Control::new("+")
            .size(24.)
            .tip("One more point")
            .enabled(*score < 100_000)
            .draw(
                ui,
                &self.assets,
                centered(pos2(x + 180., y), 48., 48.),
                "more",
            )
        {
            *score += 1;
        }
        ui.painter().text(
            pos2(x + 102., y),
            CENTER,
            *score,
            bold(if *score < 10000 { 34. } else { 23. }),
            WHITE,
        );
        let action = if *score == round.score && saved.is_none() {
            "Yes, that's right"
        } else {
            "Save correction"
        };
        let button = row.with_min_x(x + 232.).shrink2(vec2(0., 5.));
        if Control::new(action)
            .kind(Kind::Primary)
            .draw(ui, &self.assets, button, "save-score")
        {
            match feedback.save(root, round, *score) {
                Ok(()) => {
                    *draft = None;
                    self.teaching_message = None;
                }
                Err(e) => self.teaching_message = Some(Err(e)),
            }
        }
        ui.weak("Your answer helps compare pass rules locally. It won’t change the game score.");
    }

    pub(super) fn teaching(&mut self, ui: &mut Ui, now: f64) {
        if self.quick.advanced {
            if Control::new("Back to score check").button(ui, &self.assets, "back") {
                self.quick.advanced = false;
                self.teaching_message = None;
            }
            self.advanced_teaching(ui, now);
            self.teaching_notice(ui);
            return;
        }
        if let Err(e) = &self.quick.feedback {
            ui.colored_label(WARM, e);
        } else if let Some(round) = self.board.teachable {
            ui.push_id(round.id, |ui| self.check_score(ui, round));
        } else {
            ui.heading("Check a score after you play");
            let message = if !self.settings.team {
                "Switch to Team and play a round. You can check its score here."
            } else if self.worker.personal {
                "Score checks need the standard referee. You can still review a video."
            } else if self.board.score > 0 {
                "Finish the round, then click Check score below the game."
            } else {
                "Play a Team round without editing the score. When it ends, click Check score below the game."
            };
            ui.label(message);
            ui.weak("No recording or setup needed.");
        }
        ui.add_space(3.);
        ui.separator();
        ui.horizontal(|ui| {
            if Control::new("Review a clip")
                .icon("video")
                .button(ui, &self.assets, "guided")
            {
                self.teaching_message = Some(
                    crate::learning::launch("guided", self.quick.video.as_deref())
                        .map(|()| "Video review opens in a separate window.".to_owned()),
                );
            }
            ui.label(if self.quick.video.is_some() {
                "Watch a short clip from the selected replay."
            } else {
                "Optional · Watch a saved video and count along."
            });
        });
        self.teaching_notice(ui);
        if self.board.samples.remaining.is_some()
            && Control::new("Stop image sampling")
                .kind(Kind::Selected)
                .button(ui, &self.assets, "stop-sampling")
        {
            self.worker.live.lock().unwrap().set_sampling(false);
        }
        if Control::new("Advanced tools")
            .kind(Kind::Plain)
            .icon("chevron-right")
            .size(14.)
            .button(ui, &self.assets, "advanced")
        {
            self.quick.advanced = true;
            self.teaching_message = None;
        }
    }

    fn teaching_notice(&self, ui: &mut Ui) {
        if let Some(message) = &self.teaching_message {
            match message {
                Ok(text) => ui.colored_label(GREEN, text),
                Err(text) => ui.colored_label(WARM, text),
            };
        }
    }

    fn advanced_teaching(&mut self, ui: &mut Ui, now: f64) {
        let header = |ui: &mut Ui, text: &str| {
            ui.label(egui::RichText::new(text).font(bold(17.)).color(WHITE));
        };
        let mut open = None;
        let selected = self.quick.video.as_deref();
        header(ui, "Detailed review and models");
        ui.horizontal_wrapped(|ui| {
            for (action, label, tip) in [
                (
                    "review",
                    "Expert review",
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
        });
        ui.weak(format!("Live referee · {}", self.worker.model));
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
