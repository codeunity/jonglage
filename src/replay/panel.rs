//! A take owns the clock. Switching an angle changes only the view.
use super::*;
use crate::desktop::theme::*;
use egui::{Pos2, Rect};
mod browse;
mod controls;
mod scene;
#[cfg(test)]
mod tests;

type Catalog = (Vec<library::Entry>, Option<Archive>);

#[derive(Default)]
pub(super) struct Panel {
    entries: Vec<library::Entry>,
    scan: Option<mpsc::Receiver<Catalog>>,
    older: Option<Archive>,
    imported: bool,
    compare: bool,
    drawer: bool,
    rounds: bool,
    filter: browse::Filter,
}

fn seconds(ms: f64) -> String {
    let n = (ms.max(0.) / 1000.) as u64;
    format!("{}:{:02}", n / 60, n % 60)
}

impl Replay {
    pub fn open(&mut self) {
        self.last = None;
        self.panel.drawer = false;
        self.scan();
    }

    fn scan(&mut self) {
        if self.panel.scan.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.panel.scan = Some(rx);
        let include_imports = self.imports().is_none();
        std::thread::spawn(move || {
            let dir = crate::identity::home().join("recordings");
            let local = Path::new("recordings");
            let list = library::entries(recordings(&[&dir, local]));
            let old = include_imports.then(|| load_archive(local));
            let _ = tx.send((list, old));
        });
    }

    fn imports(&self) -> Option<&Archive> {
        if self.panel.imported {
            Some(&self.archive)
        } else {
            self.panel.older.as_ref()
        }
    }

    fn open_import(&mut self, i: usize) {
        self.loading = None;
        self.recording = None;
        if !self.panel.imported {
            let Some(older) = self.panel.older.take() else {
                return;
            };
            self.archive = older;
            self.panel.imported = true;
            self.source = None;
        }
        self.select(Some(Source::Saved(i)));
    }

    pub fn open_recording(&mut self, path: PathBuf) {
        if self.panel.entries.is_empty() {
            self.scan();
        }
        if self.panel.imported {
            self.panel.older = Some(std::mem::take(&mut self.archive));
            self.panel.imported = false;
        }
        self.select(None);
        self.recording = Some(path.clone());
        self.load(move || match read_desktop(&path) {
            Ok(clips) => Archive {
                clips,
                errors: vec![],
            },
            Err(e) => Archive {
                clips: vec![],
                errors: vec![format!("Could not read recording ({e})")],
            },
        });
    }

    fn live_id(&self, now: f64) -> Option<u32> {
        self.live
            .iter()
            .filter(|(_, c)| c.frames.back().is_some_and(|f| now - f.t < 1500.))
            .min_by_key(|(id, _)| **id != world::ID)
            .map(|(&id, _)| id)
    }

    fn go_live(&mut self, now: f64) {
        if let Some(id) = self.live_id(now) {
            self.loading = None;
            self.recording = None;
            self.frozen = None;
            self.select(Some(Source::Live(id)));
        }
    }

    fn poll(&mut self, ui: &Ui, now: f64) {
        let mut scanned = false;
        if let Some(rx) = &self.panel.scan {
            match rx.try_recv() {
                Ok((entries, older)) => {
                    self.panel.entries = entries;
                    if older.is_some() {
                        self.panel.older = older;
                    }
                    self.panel.scan = None;
                    scanned = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.panel.scan = None,
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(50))
                }
            }
        }
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(archive) => {
                    self.loading = None;
                    self.archive = archive;
                    self.source = None;
                    self.select((!self.archive.clips.is_empty()).then_some(Source::Saved(0)));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.archive = Archive {
                        errors: vec!["Replay reader stopped".into()],
                        ..Default::default()
                    };
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(50))
                }
            }
            return;
        }
        if self.follow
            && matches!(self.source, Some(Source::Live(_)))
            && self
                .current()
                .and_then(|c| c.frames.back())
                .is_none_or(|f| now - f.t >= 1500.)
        {
            if self.live_id(now).is_some() {
                self.go_live(now);
            } else if self.current().is_some() {
                self.pause();
            } else {
                self.select(None);
            }
        }
        if self.source.is_none() && self.recording.is_none() {
            if self.live_id(now).is_some() {
                self.go_live(now);
            } else if scanned {
                let entries = &self.panel.entries;
                if let Some(e) = entries
                    .iter()
                    .find(|e| e.kind == library::Kind::Video)
                    .or_else(|| {
                        entries
                            .iter()
                            .find(|e| e.duration.is_some_and(|d| d >= 10000.))
                    })
                    .or_else(|| entries.first())
                {
                    self.open_recording(e.path.clone());
                } else if self.imports().is_some_and(|a| !a.clips.is_empty()) {
                    self.open_import(0);
                }
            }
        }
    }

    fn clip(&self, source: Source) -> Option<&Clip> {
        match source {
            Source::Live(id) => self.frozen.as_ref().unwrap_or(&self.live).get(&id),
            Source::Saved(i) => self.archive.clips.get(i),
        }
    }

    fn current(&self) -> Option<&Clip> {
        self.clip(self.source?)
    }

    fn angles(&self) -> Vec<Source> {
        let Some(source) = self.source else {
            return vec![];
        };
        let mut sources: Vec<_> = match source {
            Source::Live(_) => self
                .frozen
                .as_ref()
                .unwrap_or(&self.live)
                .iter()
                .filter(|(_, c)| !c.frames.is_empty())
                .map(|(&id, _)| Source::Live(id))
                .collect(),
            Source::Saved(i) => {
                let group = self.archive.clips[i].angle_group;
                self.archive
                    .clips
                    .iter()
                    .enumerate()
                    .filter(|(j, c)| *j == i || (group.is_some() && group == c.angle_group))
                    .map(|(i, _)| Source::Saved(i))
                    .collect()
            }
        };
        sources.sort_by_key(|s| {
            let c = self.clip(*s).unwrap();
            (!c.fused, !c.composite, c.short_name())
        });
        sources
    }

    fn bounds(&self) -> Option<(f64, f64)> {
        self.angles()
            .into_iter()
            .filter_map(|s| {
                let frames = &self.clip(s)?.frames;
                Some((frames.front()?.t, frames.back()?.t))
            })
            .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
    }

    pub(super) fn select(&mut self, source: Option<Source>) {
        let previous = self.source;
        self.source = source;
        self.panel.compare = false;
        if let (Some(Source::Saved(from)), Some(Source::Saved(to))) = (previous, source)
            && let Some(group) = self.archive.clips[from].angle_group
            && self.archive.clips[to].angle_group == Some(group)
        {
            return;
        }
        if self.frozen.is_some() && matches!(source, Some(Source::Live(_))) {
            return;
        }
        self.frozen = None;
        self.follow = matches!(source, Some(Source::Live(_)));
        self.playing = matches!(source, Some(Source::Saved(_)));
        self.panel.rounds = false;
        self.last = None;
        self.time = self.bounds().map_or(0., |b| b.0);
        // No camera is a privileged point of view for an uncalibrated take.
        self.panel.compare = self.playing
            && self.current().is_some_and(Clip::individual)
            && self
                .angles()
                .iter()
                .filter(|&&s| self.clip(s).is_some_and(Clip::individual))
                .count()
                > 1;
    }

    fn advance(&mut self, now: f64, (start, end): (f64, f64)) {
        let dt = self
            .last
            .replace(now)
            .map_or(0., |last| (now - last).clamp(0., 250.));
        if self.follow {
            self.time = self.current().unwrap().display_time(now);
        } else if self.playing {
            self.time += dt * self.rate;
            if self.time >= end {
                self.playing = false;
            }
        }
        self.time = self.time.clamp(start, end);
    }

    pub fn show(&mut self, ui: &mut Ui, now: f64, assets: &Assets) {
        self.poll(ui, now);
        let (mut r, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let compact = r.width() < 1000.;
        if !compact || self.panel.drawer {
            let sidebar = if compact {
                r
            } else {
                area(r.left(), r.top(), 260., r.height())
            };
            self.browse(ui, assets, sidebar, compact, now);
            if compact {
                self.last = None;
                return;
            }
            r.min.x = sidebar.right() + 20.;
            let x = r.left() - 10.;
            ui.painter().line_segment(
                [egui::pos2(x, r.top()), egui::pos2(x, r.bottom())],
                (1., LINE),
            );
        }
        self.header(ui, assets, r, compact);
        r.min.y += 43.;
        if let Some(bounds) = self.bounds() {
            self.advance(now, bounds);
            self.transport(ui, assets, r, bounds, now);
            r.max.y -= 78.;
            self.scene(ui, assets, r);
            if self.follow {
                self.frozen = None;
            } else if matches!(self.source, Some(Source::Live(_))) && self.frozen.is_none() {
                self.frozen = Some(self.live.clone());
            }
            if self.playing || self.follow {
                crate::desktop::animate(ui.ctx());
            }
        } else {
            let message = if self.loading.is_some() || self.panel.scan.is_some() {
                "Opening replay…"
            } else if let Some(err) = self.archive.errors.first() {
                err
            } else {
                "Choose a session or drop a recording ZIP or tracking log here."
            };
            ui.painter_at(r)
                .text(r.center(), CENTER, message, regular(15.), LIGHT);
        }
    }
}

impl Clip {
    fn individual(&self) -> bool {
        !self.fused && !self.composite
    }
    pub(super) fn short_name(&self) -> &str {
        if self.fused || self.composite {
            "Combined"
        } else {
            self.name.rsplit('·').next().unwrap_or_default().trim()
        }
    }
}
