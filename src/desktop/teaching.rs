use super::*;
use crate::quick::{Feedback, Round};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Score,
    Choices,
    Record,
    Ball,
    Collect,
}

pub(super) struct Quick {
    root: PathBuf,
    feedback: Result<Feedback, String>,
    draft: Option<(u64, u32)>,
    video: Option<PathBuf>,
    page: Page,
    photos: bool,
    guide: Option<std::process::Child>,
}

impl Quick {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            feedback: Feedback::load(&root),
            root,
            draft: None,
            video: None,
            page: Page::Score,
            photos: false,
            guide: None,
        }
    }

    pub(super) fn actual(&self, id: u64) -> Option<u32> {
        self.feedback.as_ref().ok()?.actual(id)
    }

    fn open_ball(&mut self) {
        // Check for previous sessions only when entering this page.
        self.photos = fs::read_dir(self.root.join("bursts")).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.path().join("burst.json").is_file())
        });
        self.page = Page::Ball;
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
        self.quick.page = Page::Score;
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

    fn start_guide(&mut self, action: &str, path: Option<PathBuf>) {
        if self.quick.guide.is_some() {
            self.teaching_message = Some(Ok("Finish or close the open guide first.".into()));
            return;
        }
        self.teaching_message = Some(crate::learning::launch(action, path.as_deref()).map(
            |child| {
                self.quick.guide = Some(child);
                "Continue in the teaching window.".to_owned()
            },
        ));
    }

    pub(super) fn poll_teaching(&mut self, lesson: Option<PathBuf>) {
        if let Some(child) = &mut self.quick.guide {
            let status = child.try_wait();
            if !matches!(status, Ok(None)) {
                self.quick.guide = None;
                self.teaching_message = None;
                match status {
                    // A guide can request setup, never consent. Recording and
                    // sampling each need another click on the dashboard.
                    Ok(Some(exit)) if matches!(exit.code(), Some(23 | 24)) => {
                        self.open_teaching();
                        if exit.code() == Some(23) {
                            self.quick.page = Page::Record;
                        } else {
                            self.quick.open_ball();
                            if self.quick.photos {
                                self.quick.page = Page::Collect;
                            }
                        }
                    }
                    Ok(Some(exit)) if exit.success() => {}
                    _ => {
                        self.teaching_message =
                            Some(Err("The guide closed early. Please try again.".into()))
                    }
                }
            }
        }
        if let Some(path) = lesson {
            if self.quick.guide.is_none() && self.dialog.is_none() {
                self.open_teaching();
                self.start_guide("coach", Some(path));
            } else {
                self.message = Some("Round saved. Open Improve scoring when you’re ready.".into());
            }
        }
    }

    pub(super) fn teaching(&mut self, ui: &mut Ui, now: f64) {
        if self.quick.page != Page::Score
            && Control::new("Back")
                .kind(Kind::Plain)
                .button(ui, &self.assets, "teaching-back")
        {
            self.quick.page = match self.quick.page {
                Page::Collect => Page::Ball,
                Page::Ball | Page::Record => Page::Choices,
                _ => Page::Score,
            };
            self.teaching_message = None;
        }
        match self.quick.page {
            Page::Score => self.score_guide(ui),
            Page::Choices => self.teaching_choices(ui),
            Page::Record => self.record_guide(ui, now),
            Page::Ball | Page::Collect => self.ball_guide(ui, now),
        }
        self.teaching_notice(ui);
        if self.board.samples.remaining.is_some()
            && !matches!(self.quick.page, Page::Ball | Page::Collect)
            && Control::new("Stop image sampling")
                .kind(Kind::Selected)
                .button(ui, &self.assets, "stop-sampling")
        {
            self.worker.live.lock().unwrap().set_sampling(false);
        }
    }

    fn score_guide(&mut self, ui: &mut Ui) {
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
                self.start_guide("guided", self.quick.video.clone());
            }
            ui.label(if self.quick.video.is_some() {
                "Watch a short clip from the selected replay."
            } else {
                "Optional · Watch a saved video and count along."
            });
        });
        if Control::new("More ways to teach")
            .kind(Kind::Plain)
            .icon("chevron-right")
            .size(15.)
            .button(ui, &self.assets, "choices")
        {
            self.quick.page = Page::Choices;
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

    fn teaching_choices(&mut self, ui: &mut Ui) {
        ui.heading("What would you like to work on?");
        ui.add_space(4.);
        for (id, name, icon, hint) in [
            (
                "coach",
                "Improve scoring",
                "chart-no-axes-column",
                "Continue where you left off.",
            ),
            (
                "record-lesson",
                "Record a round",
                "circle-dot",
                "Make a 20-second clip for scoring.",
            ),
            (
                "ball",
                "Find the ball",
                "circle-dot",
                "Show where the ball is in a photo.",
            ),
            (
                "check-replay",
                "Check replays",
                "box",
                "See how well tracking fills gaps.",
            ),
        ] {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(216., 44.), egui::Sense::hover());
                if Control::new(name).icon(icon).draw(ui, &self.assets, r, id) {
                    self.teaching_message = None;
                    match id {
                        "ball" => self.quick.open_ball(),
                        "record-lesson" => self.quick.page = Page::Record,
                        _ => self.start_guide(id, None),
                    }
                }
                ui.label(hint);
            });
        }
        ui.weak(format!("Live referee · {}", self.worker.model));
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

    fn record_guide(&mut self, ui: &mut Ui, now: f64) {
        ui.heading("Record 20 seconds of Team play");
        if self.board.recording.is_some() || self.board.saving {
            ui.label("Finish your current recording first.");
        } else if self.worker.personal {
            ui.label("Choose standard rules in Improve scoring before recording a teaching round.");
        } else if self.board.score != 0 || self.board.paused {
            ui.label("Finish the current round and come back when the game is ready.");
        } else if !self.settings.team {
            ui.label("Scoring lessons use Team play.");
            if Control::new("Switch to Team").button(ui, &self.assets, "guide-team") {
                self.settings.team = true;
            }
        } else {
            ui.label("Play normally. After 20 seconds the video stops and the guide opens.");
            if self.laptop_ready(ui, now) {
                ui.weak("Ask everyone first. All connected camera views stay on this laptop. The mic stays off.");
                if Control::new("Record & review")
                    .icon("circle-dot")
                    .enabled(self.quick.guide.is_none())
                    .kind(Kind::Primary)
                    .button(ui, &self.assets, "record-and-review")
                {
                    let result = self.worker.live.lock().unwrap().record_lesson();
                    match result {
                        Ok(()) => self.dialog = None,
                        Err(err) => self.teaching_message = Some(Err(err)),
                    }
                }
                if self.quick.guide.is_some() {
                    ui.weak("Close the open teaching window to start.");
                }
            }
        }
    }

    fn ball_guide(&mut self, ui: &mut Ui, now: f64) {
        ui.heading("Find the ball");
        let photos = self.quick.photos || self.board.samples.random + self.board.samples.hard > 0;
        let collecting = self.board.samples.remaining.is_some() || self.board.samples.saving;
        if let Some(error) = &self.board.samples.error {
            ui.colored_label(WARM, error);
        }
        if let Some(left) = self.board.samples.remaining {
            ui.label(format!(
                "Keep playing. Saving laptop photos for up to {} more.",
                view::clock(left.as_secs_f64() * 1000.)
            ));
            if Control::new("Stop sampling")
                .icon("circle-stop")
                .kind(Kind::Selected)
                .button(ui, &self.assets, "sample-stop")
            {
                self.worker.live.lock().unwrap().set_sampling(false);
            }
        } else if self.board.samples.saving {
            ui.label("Finishing your photos…");
        } else if !photos || self.quick.page == Page::Collect {
            ui.label("Play normally. Come back here after a round to mark a photo.");
            if self.laptop_ready(ui, now) {
                ui.weak("Ask everyone first. Full laptop photos stay here until deleted. No sound or phone pictures. Stops in 15 minutes or when the camera closes.");
                if Control::new("Save samples")
                    .icon("circle-dot")
                    .kind(Kind::Primary)
                    .button(ui, &self.assets, "sample-consent")
                {
                    self.worker.live.lock().unwrap().set_sampling(true);
                    self.quick.page = Page::Ball;
                }
            }
            return;
        } else {
            ui.label(
                "Click the centre of the ball, then its edge. Each answer saves automatically.",
            );
        }
        if !photos {
            return;
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if Control::new("Mark a photo")
                .kind(Kind::Primary)
                .button(ui, &self.assets, "balls")
            {
                self.start_guide("balls", None);
            }
            if Control::new("Compare detectors").button(ui, &self.assets, "check-vision") {
                self.start_guide("check-vision", None);
            }
            if !collecting
                && Control::new("Collect more").kind(Kind::Plain).button(
                    ui,
                    &self.assets,
                    "collect-more",
                )
            {
                self.quick.page = Page::Collect;
            }
            if Control::new("Open samples").kind(Kind::Plain).button(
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
                self.teaching_message = fs::create_dir_all(&path)
                    .and_then(|_| {
                        crate::learning::independent_process(open.as_ref())
                            .arg(path)
                            .spawn()
                    })
                    .err()
                    .map(|e| Err(format!("Could not open samples. {e}")));
            }
        });
    }
}
