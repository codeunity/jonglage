use super::*;
use crate::quick::{Feedback, Round};
use std::{path::Path, process::Child};

pub(super) struct Quick {
    root: PathBuf,
    feedback: Result<Feedback, String>,
    draft: Option<(u64, u32)>,
    photos: bool,
    guide: Option<Child>,
    pub(super) error: Option<String>,
    pub(super) launch: fn(&str, Option<&Path>) -> Result<Child, String>,
}

impl Quick {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            feedback: Feedback::load(&root),
            root,
            draft: None,
            photos: false,
            guide: None,
            error: None,
            launch: crate::learning::launch,
        }
    }

    pub(super) fn actual(&self, id: u64) -> Option<u32> {
        self.feedback.as_ref().ok()?.actual(id)
    }
}

impl Dashboard {
    pub(super) fn teaching_button(&mut self, ui: &Ui, rect: Rect) {
        let open = self.quick.guide.is_some();
        if Control::new("Teaching")
            .size(15.)
            .icon("chart-no-axes-column")
            .selected(open)
            .enabled(!open)
            .tip(if open {
                "The teaching window is open"
            } else {
                "Review a recorded session"
            })
            .draw(ui, &self.assets, rect, "teaching")
        {
            // Keep the game or Replay in place. Only pass along a selected
            // video archive. Tracking-only replays have no pictures to teach.
            let video = if self.dialog == Some(Dialog::Replay) {
                self.replay.review_video().map(ToOwned::to_owned)
            } else {
                None
            };
            self.start_guide("sessions", video.as_deref());
        }
    }

    fn guide_error(&mut self, message: String) {
        if matches!(self.dialog, Some(Dialog::Replay | Dialog::Photos)) {
            self.quick.error = Some(message);
        } else {
            self.message = Some(message);
        }
    }

    fn start_guide(&mut self, action: &str, path: Option<&Path>) {
        if self.quick.guide.is_some() {
            self.guide_error("Continue in the open teaching window.".into());
            return;
        }
        self.quick.error = None;
        match (self.quick.launch)(action, path) {
            Ok(child) => self.quick.guide = Some(child),
            Err(error) => self.guide_error(error),
        }
    }

    pub(super) fn poll_teaching(&mut self, ctx: &egui::Context) {
        let Some(child) = &mut self.quick.guide else {
            return;
        };
        let code = match child.try_wait() {
            Ok(None) => return,
            Ok(Some(exit)) => exit.code(),
            Err(_) => None,
        };
        self.quick.guide = None;
        self.quick.error = None;
        self.finish_guide(ctx, code);
    }

    pub(super) fn finish_guide(&mut self, ctx: &egui::Context, code: Option<i32>) {
        // Only display setup. A guide can never start or stop recording.
        match code {
            Some(0) => {}
            Some(23) if self.board.recording.is_some() || self.board.saving => {
                self.guide_error("Finish the current recording first.".into());
            }
            Some(23) if self.board.cameras.is_empty() => {
                self.inputs.refresh(ctx);
                self.dialog = Some(Dialog::Cameras);
            }
            Some(23) => self.toggle_record(ctx),
            Some(24) => self.open_photos(),
            _ => self.guide_error("Teaching closed early. Please try again.".into()),
        }
    }

    pub(super) fn open_score_check(&mut self) {
        self.quick.draft = None;
        self.quick.error = None;
        self.dialog = Some(Dialog::CheckScore);
    }

    pub(super) fn score_check(&mut self, ui: &mut Ui) {
        if let Err(e) = &self.quick.feedback {
            ui.colored_label(WARM, e);
        } else if let Some(round) = self.board.teachable {
            ui.push_id(round.id, |ui| self.check_score(ui, round));
        } else {
            ui.label(
                "The last round is no longer available. Check the next Team score after you play.",
            );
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
                    self.quick.error = feedback.forget(root, round.id).err();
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
                    self.quick.error = None;
                }
                Err(e) => self.quick.error = Some(e),
            }
        }
        ui.weak("Your answer helps compare pass rules locally. It won’t change the game score.");
    }

    pub(super) fn open_photos(&mut self) {
        // Check the disk only when entering this dialog.
        self.quick.photos = fs::read_dir(self.quick.root.join("bursts")).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.path().join("burst.json").is_file())
        });
        self.quick.error = None;
        self.dialog = Some(Dialog::Photos);
    }

    fn laptop_ready(&mut self, ui: &mut Ui, now: f64) -> bool {
        if self.board.cameras.get(&0).is_some_and(|c| c.fresh(now)) {
            return true;
        }
        if self.inputs.start_when_ready || self.worker.live.lock().unwrap().capture.is_some() {
            ui.label("Waiting for the laptop camera…");
        } else {
            if let Some(error) = &self.inputs.error {
                ui.colored_label(WARM, error);
            }
            if Control::new("Start laptop camera").icon("video").button(
                ui,
                &self.assets,
                "guide-camera",
            ) {
                self.toggle_laptop(ui.ctx());
            }
        }
        false
    }

    pub(super) fn photos(&mut self, ui: &mut Ui, now: f64) {
        let photos = self.quick.photos || self.board.samples.random + self.board.samples.hard > 0;
        if let Some(error) = &self.board.samples.error {
            ui.colored_label(WARM, error);
        }
        if photos {
            ui.label("Show Jonglage where the ball is in a saved photo.");
            ui.horizontal(|ui| {
                if Control::new("Mark a photo")
                    .kind(Kind::Primary)
                    .enabled(self.quick.guide.is_none())
                    .button(ui, &self.assets, "balls")
                {
                    self.start_guide("balls", None);
                }
                if Control::new("Open photos").kind(Kind::Plain).button(
                    ui,
                    &self.assets,
                    "samples-folder",
                ) {
                    let path = sampling::directory();
                    let open = if cfg!(windows) {
                        "explorer.exe"
                    } else {
                        "xdg-open"
                    };
                    self.quick.error = fs::create_dir_all(&path)
                        .and_then(|_| {
                            crate::learning::independent_process(open.as_ref())
                                .arg(path)
                                .spawn()
                        })
                        .err()
                        .map(|e| format!("Could not open photos. {e}"));
                }
            });
            if self.quick.guide.is_some() {
                ui.weak("Finish or close the open guide first.");
            }
            ui.separator();
        }
        if let Some(left) = self.board.samples.remaining {
            ui.label(format!(
                "Keep playing. Saving laptop photos for up to {} more.",
                view::clock(left.as_secs_f64() * 1000.)
            ));
            if Control::new("Stop photos")
                .icon("circle-stop")
                .kind(Kind::Selected)
                .button(ui, &self.assets, "sample-stop")
            {
                self.worker.live.lock().unwrap().set_sampling(false);
            }
        } else if self.board.samples.saving {
            ui.label("Finishing your photos…");
        } else {
            if !photos {
                ui.label("Save a few moments while you play. Come here later to mark the ball.");
            }
            if self.laptop_ready(ui, now) {
                ui.weak("Ask everyone first. Full laptop photos stay here until deleted. No sound or phone pictures. Stops in 15 minutes or when the camera closes.");
                if Control::new("Save photos")
                    .icon("circle-dot")
                    .kind(if photos { Kind::Normal } else { Kind::Primary })
                    .button(ui, &self.assets, "sample-consent")
                {
                    self.worker.live.lock().unwrap().set_sampling(true);
                }
            }
        }
    }
}
