//! Sessions are listed once per take. Angles belong to the player.
use super::*;
use library::Kind as FileKind;

#[derive(Default)]
pub(super) struct Filter {
    kind: Option<FileKind>,
    revealed: Option<egui::Id>,
    short: bool,
}

enum Choice {
    Live,
    File(PathBuf),
    Import(usize),
    Round(usize),
}

impl Replay {
    pub(super) fn browse(
        &mut self,
        ui: &mut Ui,
        assets: &Assets,
        mut r: Rect,
        compact: bool,
        now: f64,
    ) {
        let w = (r.width() - 6. - if compact { 42. } else { 0. }) / 2.;
        for (i, (label, id)) in [("Sessions", "browse-sessions"), ("Rounds", "browse-rounds")]
            .into_iter()
            .enumerate()
        {
            let rect = area(r.left() + i as f32 * (w + 6.), r.top(), w, 36.);
            if Control::new(label)
                .size(15.)
                .selected(self.panel.rounds == (i == 1))
                .draw(ui, assets, rect, id)
            {
                self.panel.rounds = i == 1;
            }
        }
        if compact
            && Control::new("").icon("x").tip("Back to replay").draw(
                ui,
                assets,
                area(r.right() - 36., r.top(), 36., 36.),
                "back-to-replay",
            )
        {
            self.panel.drawer = false;
            return;
        }
        r.min.y += 44.;
        if !self.panel.rounds {
            let w = (r.width() - 8.) / 3.;
            for (i, (name, id, kind, hint)) in [
                (
                    "All",
                    "browse-all",
                    None,
                    "All recordings and imported sessions",
                ),
                (
                    "Video",
                    "browse-video",
                    Some(FileKind::Video),
                    "Recordings with video and tracking",
                ),
                (
                    "Auto",
                    "browse-auto",
                    Some(FileKind::Auto),
                    "Automatically saved tracking logs",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let rect = area(r.left() + i as f32 * (w + 4.), r.top(), w, 31.);
                let style = if self.panel.filter.kind == kind {
                    Kind::Normal
                } else {
                    Kind::Plain
                };
                if Control::new(name)
                    .size(14.)
                    .kind(style)
                    .tip(hint)
                    .draw(ui, assets, rect, id)
                {
                    self.panel.filter.kind = kind;
                }
            }
            r.min.y += 38.;
            if self.panel.filter.kind.is_none() {
                let count = self.panel.entries.iter().filter(|e| short_log(e)).count();
                if count > 0 {
                    let action = if self.panel.filter.short {
                        "Hide"
                    } else {
                        "Show"
                    };
                    if Control::new(&format!("{action} short auto-saves ({count})"))
                        .kind(Kind::Plain)
                        .size(13.)
                        .tip("Tracking logs shorter than 30 seconds. Auto always shows all logs.")
                        .draw(
                            ui,
                            assets,
                            area(r.left(), r.top(), r.width(), 28.),
                            "short-logs",
                        )
                    {
                        self.panel.filter.short = !self.panel.filter.short;
                    }
                    r.min.y += 32.;
                }
            }
        }
        if r.height() < 1. {
            return;
        }
        let mut list = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("replay-list")
                .max_rect(r)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        list.set_clip_rect(r.intersect(ui.clip_rect()));
        list.spacing_mut().item_spacing.y = 5.;
        let kind = self.panel.filter.kind.map(|k| k as u8);
        let mut revealed = self.panel.filter.revealed;
        let choice = egui::ScrollArea::vertical()
            .id_salt((self.panel.rounds, kind))
            .auto_shrink([false, false])
            .min_scrolled_height(0.)
            .show(&mut list, |ui| {
                ui.set_width((ui.available_width() - 8.).max(1.));
                if self.panel.rounds {
                    revealed = None;
                    self.round_list(ui, assets)
                } else {
                    self.session_list(ui, assets, now, &mut revealed)
                }
            })
            .inner;
        self.panel.filter.revealed = revealed;
        if let Some(choice) = choice {
            self.panel.drawer = false;
            match choice {
                Choice::Live => self.go_live(now),
                Choice::File(path) => self.open_recording(path),
                Choice::Import(i) => self.open_import(i),
                Choice::Round(i) => self.jump_round(i),
            }
        }
    }

    fn session_list(
        &self,
        ui: &mut Ui,
        assets: &Assets,
        now: f64,
        revealed: &mut Option<egui::Id>,
    ) -> Option<Choice> {
        let kind = self.panel.filter.kind;
        let mut selected = None;
        if kind.is_none() && self.live_id(now).is_some() {
            let active = matches!(self.source, Some(Source::Live(_)));
            let row = Card {
                icon: "circle-dot",
                title: "Live buffer",
                detail: "Last 30 seconds",
                value: String::new(),
                active,
            }
            .draw(ui, assets, "live");
            if active {
                selected = Some(row.clone());
            }
            if row
                .on_hover_text("Return to the latest frames from the connected cameras")
                .clicked()
            {
                return Some(Choice::Live);
            }
        }
        let mut date = "";
        for entry in &self.panel.entries {
            if kind.is_some_and(|k| k != entry.kind) {
                continue;
            }
            let active = self.recording.as_ref() == Some(&entry.path);
            if kind.is_none() && !self.panel.filter.short && !active && short_log(entry) {
                continue;
            }
            if date != entry.date {
                date = &entry.date;
                section(ui, date);
            }
            let row = session_card(entry, active).draw(ui, assets, &entry.path);
            if active {
                selected = Some(row.clone());
            }
            if row
                .on_hover_ui(|ui| {
                    ui.strong(&entry.title);
                    if entry.estimated {
                        ui.label("Combined 3D available from estimated camera positions");
                    }
                    ui.label(format!(
                        "{}  {}  ·  {}  ·  {}",
                        entry.date,
                        entry.time,
                        file_label(entry.kind).1,
                        duration(entry.duration)
                    ));
                    ui.label(entry.path.display().to_string());
                })
                .clicked()
            {
                return Some(Choice::File(entry.path.clone()));
            }
        }
        if kind.is_none()
            && let Some(old) = self.imports()
            && !old.clips.is_empty()
        {
            section(ui, "Earlier imports");
            for group in import_groups(old) {
                let i = group[0];
                let c = &old.clips[i];
                let active = self.panel.imported
                    && matches!(self.source, Some(Source::Saved(j)) if group.contains(&j));
                let views = group.iter().map(|&j| &old.clips[j]);
                let bounds = views
                    .clone()
                    .filter_map(|v| Some((v.frames.front()?.t, v.frames.back()?.t)))
                    .reduce(|(a, b), (x, y)| (a.min(x), b.max(y)));
                let angles = views.clone().filter(|v| !v.composite && !v.fused).count();
                let (title, detail) = if c.angle_group.is_some() {
                    (
                        c.name
                            .rsplit_once('·')
                            .map_or(c.name.as_str(), |(name, _)| name.trim()),
                        match angles {
                            0 => "Combined view".into(),
                            1 => "1 camera".into(),
                            n => format!("{n} cameras"),
                        },
                    )
                } else if let Some((source, title)) = c.name.split_once(" · ") {
                    // The distinguishing session number belongs at the front
                    // even when a narrow pane has to truncate the caption.
                    (title, format!("{source} · {} rounds", c.rallies.len()))
                } else {
                    (c.name.as_str(), format!("{} rounds", c.rallies.len()))
                };
                let row = Card {
                    icon: "box",
                    title,
                    detail: &detail,
                    value: duration(bounds.map(|(a, b)| b - a)),
                    active,
                }
                .draw(ui, assets, ("import", i));
                if active {
                    selected = Some(row.clone());
                }
                if row
                    .on_hover_ui(|ui| {
                        for view in views {
                            ui.label(&view.name);
                        }
                    })
                    .clicked()
                {
                    return Some(Choice::Import(i));
                }
            }
        } else if date.is_empty() {
            section(
                ui,
                if self.panel.scan.is_some() {
                    "Finding sessions…"
                } else {
                    match kind {
                        Some(FileKind::Video) => "No video recordings",
                        Some(FileKind::Auto) => "No auto-saves",
                        _ => "No saved sessions",
                    }
                },
            );
        }
        // Bring an automatically opened or dropped file into view once.
        // Scrolling away to browse other days must remain possible.
        if let Some(row) = &selected
            && *revealed != Some(row.id)
            && !ui.clip_rect().contains_rect(row.rect)
        {
            row.scroll_to_me(Some(egui::Align::Center));
        }
        *revealed = selected.map(|s| s.id);
        None
    }

    fn round_list(&self, ui: &mut Ui, assets: &Assets) -> Option<Choice> {
        let Some(c) = self.current() else {
            section(ui, "Choose a session first");
            return None;
        };
        if c.rallies.is_empty() {
            section(ui, "No rounds in this view");
            return None;
        }
        let zero = self.bounds()?.0;
        let best = c.rallies.iter().map(Rally::total).max().unwrap_or(0);
        section(ui, &format!("{} rounds  ·  Best {best}", c.rallies.len()));
        for (i, rally) in c.rallies.iter().enumerate() {
            let count = rally.total();
            let active = (rally.start..=rally.stop).contains(&self.time);
            let title = if rally.carried > 0 {
                "Continued".into()
            } else {
                format!("Round {}", i + 1)
            };
            let detail = format!(
                "{} – {}",
                seconds(rally.start - zero),
                seconds(rally.stop - zero)
            );
            let value = if rally.carried > 0 && !rally.unfinished {
                format!("{} → {count}", rally.carried)
            } else if rally.unfinished {
                format!("{count} so far")
            } else if count == 1 {
                "1 touch".into()
            } else {
                format!("{count} touches")
            };
            if (Card {
                icon: if count == best && best > 0 {
                    "trophy"
                } else {
                    "play"
                },
                title: &title,
                detail: &detail,
                value,
                active,
            })
            .draw(ui, assets, ("round", i))
            .on_hover_text(if rally.carried > 0 {
                format!("This round was already at {} when the file started. Play from the first available frame.",rally.carried)
            } else if rally.unfinished {
                "The recording ends before this round finishes.".into()
            } else {
                format!("Play {title} from {}", clock(rally.start - zero))
            })
            .clicked()
            {
                return Some(Choice::Round(i));
            }
        }
        None
    }
}

fn short_log(e: &library::Entry) -> bool {
    e.kind == FileKind::Auto && e.duration.is_some_and(|d| d < 30_000.)
}

fn duration(ms: Option<f64>) -> String {
    match ms {
        Some(ms) if ms < 1000. => "<1 s".into(),
        Some(ms) => seconds(ms),
        None => "—".into(),
    }
}

fn section(ui: &mut Ui, label: &str) {
    let (_, r) = ui.allocate_space(vec2(ui.available_width(), 25.));
    ui.painter().text(
        r.left_center() + vec2(3., 1.),
        LEFT,
        label,
        bold(13.),
        MUTED,
    );
}

// A legacy session can have a combined view and several individual angles.
// Ungrouped clips are independent, even when adjacent in one archive.
fn import_groups(archive: &Archive) -> Vec<Vec<usize>> {
    let mut groups = Vec::<Vec<usize>>::new();
    let mut positions = HashMap::new();
    for (i, clip) in archive.clips.iter().enumerate() {
        let next = groups.len();
        let index = clip
            .angle_group
            .map_or(next, |group| *positions.entry(group).or_insert(next));
        if index == next {
            groups.push(Vec::new());
        }
        groups[index].push(i);
    }
    groups
}

fn file_label(kind: FileKind) -> (&'static str, &'static str) {
    match kind {
        FileKind::Auto => ("history", "Auto-save"),
        FileKind::Video => ("video", "Video + tracking"),
        FileKind::Tracking => ("chart-no-axes-column", "Tracking"),
    }
}

fn session_card(entry: &library::Entry, active: bool) -> Card<'_> {
    let (icon, kind) = file_label(entry.kind);
    let name = entry
        .title
        .strip_prefix(&entry.date)
        .and_then(|s| s.strip_prefix(" - "))
        .unwrap_or(&entry.title);
    let (title, detail) = if entry.time.is_empty() {
        (name, kind)
    } else {
        (
            entry.time.as_str(),
            match name {
                "Auto-save" if entry.estimated => "Auto-save · Combined",
                "Video session" if entry.estimated => "Video · Combined",
                "Styled" if entry.estimated => "Styled · Combined",
                "Video session" if entry.kind == FileKind::Video => kind,
                "Styled" if entry.kind == FileKind::Tracking => "Styled tracking copy",
                _ => name,
            },
        )
    };
    Card {
        icon,
        title,
        detail,
        value: duration(entry.duration),
        active,
    }
}

struct Card<'a> {
    icon: &'a str,
    title: &'a str,
    detail: &'a str,
    value: String,
    active: bool,
}

impl Card<'_> {
    fn draw(&self, ui: &mut Ui, assets: &Assets, key: impl std::hash::Hash) -> egui::Response {
        let (_, r) = ui.allocate_space(vec2(ui.available_width(), 51.));
        let row = ui
            .interact(r, ui.make_persistent_id(key), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        row.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("{} {} {}", self.title, self.detail, self.value),
            )
        });
        if row.gained_focus() {
            row.scroll_to_me(None);
        }
        if !ui.is_rect_visible(r) {
            return row;
        }
        let p = ui.painter();
        let hot = row.hovered() || row.has_focus();
        let r = if row.is_pointer_button_down_on() {
            r.shrink(1.)
        } else {
            r
        };
        p.rect_filled(
            r,
            9,
            if self.active {
                Color32::from_rgb(62, 40, 25)
            } else {
                SURFACE
            },
        );
        if hot {
            p.rect_filled(r, 9, white_overlay(24));
        }
        outline(
            p,
            r,
            9,
            if row.has_focus() {
                WARM
            } else if self.active {
                ORANGE
            } else {
                LINE
            },
        );
        let accent = if self.icon == "circle-dot" {
            GREEN
        } else if self.active || self.icon == "trophy" {
            WARM
        } else {
            LIGHT
        };
        assets.icon(p, self.icon, r.left_center() + vec2(20., 0.), 18., accent);
        let right = p.text(
            r.right_center() - vec2(11., 0.),
            RIGHT,
            &self.value,
            bold(13.),
            if self.active { WARM } else { LIGHT },
        );
        let left = r.left() + 38.;
        let width = (right.left() - left - 6.).max(1.);
        for (text, dy, font, color) in [
            (self.title, -10., bold(15.), WHITE),
            (self.detail, 10., regular(13.), LIGHT),
        ] {
            let mut line = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
            line.wrap = egui::text::TextWrapping::truncate_at_width(width);
            let text = p.layout_job(line);
            p.galley(
                Pos2::new(left, r.center().y + dy - text.size().y * 0.5),
                text,
                color,
            );
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_all_angles_but_keeps_standalone_imports_separate() {
        let clips = [None, None, Some(0), Some(5), Some(0)]
            .into_iter()
            .map(|angle_group| Clip {
                angle_group,
                ..Default::default()
            })
            .collect();
        let archive = Archive {
            clips,
            ..Default::default()
        };
        assert_eq!(
            import_groups(&archive),
            vec![vec![0], vec![1], vec![2, 4], vec![3]]
        );
    }

    #[test]
    fn same_timestamp_has_distinct_video_and_styled_labels() {
        let mut entry = library::Entry {
            path: PathBuf::new(),
            date: "01 Jan 2024".into(),
            time: "00:10:00".into(),
            title: "Video session".into(),
            kind: FileKind::Video,
            duration: Some(123_456.),
            start: None,
            estimated: false,
        };
        let card = session_card(&entry, false);
        assert_eq!(card.value, "2:03");
        assert_eq!(card.detail, "Video + tracking");
        entry.title = format!("{} - Styled", entry.date);
        entry.kind = FileKind::Tracking;
        assert_eq!(session_card(&entry, false).detail, "Styled tracking copy");
        entry.estimated = true;
        assert_eq!(session_card(&entry, false).detail, "Styled · Combined");
    }
}
