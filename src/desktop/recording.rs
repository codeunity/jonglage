use super::*;

#[derive(Default)]
pub(super) struct Inputs {
    names: Vec<String>,
    scan: Option<mpsc::Receiver<Result<Vec<String>, String>>>,
    error: Option<String>,
}

impl Inputs {
    pub(super) fn refresh(&mut self, ctx: &egui::Context) {
        if self.scan.is_some() {
            return;
        }
        self.error = None;
        let (tx, rx) = mpsc::channel();
        self.scan = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(microphone::names());
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.scan else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(Ok(names)) => self.names = names,
            _ => {
                self.names.clear();
                self.error =
                    Some("Could not check audio inputs. Refresh or choose Video only.".into());
            }
        }
        self.scan = None;
    }

    fn selected(&self, saved: &str) -> Option<String> {
        if saved.is_empty() {
            microphone::onboard(&self.names).map(str::to_owned)
        } else {
            // Never substitute a different input if a saved mic disappears.
            self.names
                .iter()
                .find(|name| name.as_str() == saved)
                .cloned()
        }
    }
}

impl Dashboard {
    pub(super) fn record_session(&mut self, ui: &mut Ui, now: f64) {
        self.microphones.poll();
        ui.spacing_mut().item_spacing.y = 12.;
        ui.label("Ask everyone first. All camera views and tracking stay on this laptop. Recording stops after 15 minutes.");
        if self.settings.team {
            ui.weak("When you finish, open Teaching to review the video.");
        }
        ui.horizontal(|ui| {
            for (voice, label) in [(true, "Video + mic"), (false, "Video only")] {
                if Control::new(label)
                    .size(15.)
                    .selected(self.settings.record_voice == voice)
                    .button(ui, &self.assets, label)
                {
                    self.settings.record_voice = voice;
                }
            }
        });
        let voice = self.settings.record_voice;
        let mut mic = None;
        if voice {
            let scanning = self.microphones.scan.is_some();
            let saved = &mut self.settings.microphone;
            let selected = self.microphones.selected(saved);

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Microphone").font(bold(17.)));
                if Control::new("Refresh").size(14.).enabled(!scanning).button(
                    ui,
                    &self.assets,
                    "refresh-mics",
                ) {
                    self.microphones.refresh(ui.ctx());
                }
            });
            let label = if scanning {
                "Finding microphones…"
            } else {
                selected.as_deref().unwrap_or("Select a microphone")
            };
            ui.add_enabled_ui(!scanning, |ui| {
                egui::ComboBox::from_id_salt("microphones")
                    .width(ui.available_width())
                    .truncate()
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for name in &self.microphones.names {
                            let this = selected.as_ref() == Some(name);
                            if ui.selectable_label(this, name).clicked() {
                                *saved = name.clone();
                            }
                        }
                    });
            });
            if !scanning {
                mic = self.microphones.selected(saved);
                if let Some(err) = &self.microphones.error {
                    ui.colored_label(WARM, err);
                } else if mic.is_none() {
                    let message = if saved.is_empty() {
                        "Select an input or choose Video only."
                    } else {
                        "Saved microphone unavailable. Select another input or choose Video only."
                    };
                    ui.colored_label(WARM, message);
                } else if mic.as_deref() == microphone::onboard(&self.microphones.names) {
                    ui.colored_label(GREEN, "Laptop microphone selected");
                }
            }
            ui.label("The microphone records everyone in the room.");
            ui.weak(
                "Mute game sounds to hear your own count more clearly. Phone microphones stay off.",
            );
        } else {
            ui.weak("The microphone stays off. Automatic tracking never records audio.");
        }
        let ready =
            (!voice || mic.is_some()) && !self.board.cameras.is_empty() && !self.board.saving;
        if Control::new("Start recording")
            .icon("circle-dot")
            .kind(Kind::Primary)
            .enabled(ready)
            .button(ui, &self.assets, "start-recording")
        {
            let initial = {
                let live = self.worker.live.lock().unwrap();
                Start::from_game(now, &live.game)
            };
            match Recording::start(initial, mic) {
                Ok(rec) => self.worker.live.lock().unwrap().start_recording(rec, now),
                Err(err) => self.message = Some(err),
            }
            self.dialog = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn microphone_choice_never_falls_back_to_a_headset() {
        let mut inputs = Inputs::default();
        let laptop = "Microphone Array on SoundWire Device (Cirrus Logic XU)";
        inputs.names = vec!["Headset Microphone (EPOS C10)".into(), laptop.into()];
        assert_eq!(inputs.selected("").as_deref(), Some(laptop));
        inputs.names.pop();
        assert_eq!(inputs.selected(laptop), None);
        assert_eq!(inputs.selected(""), None);
        assert!(inputs.selected(&inputs.names[0]).is_some());
        assert!(Settings::default().record_voice);
    }
}
