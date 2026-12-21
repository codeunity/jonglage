use super::*;
use crate::packets::{Ball, Stamp};
use live::Camera;
#[test]
fn settings_round_trip_and_keep_output_device() {
    let existing: Settings = serde_json::from_str(r#"{"speaker":"Old speaker"}"#).unwrap();
    assert!(Settings::default().auto_tracking);
    assert!(existing.auto_tracking);
    let dir = std::env::temp_dir().join(format!("jonglage-sound-test-{}", std::process::id()));
    let path = dir.join("settings.json");
    let s = Settings {
        muted: true,
        team: false,
        auto_tracking: false,
        record_voice: false,
        microphone: "Integrated microphone".into(),
        speaker: "USB Speakers".into(),
        hand: "hand-short".into(),
        groin: "groin-ui".into(),
        video_device: "Laptop".into(),
    };
    save(&path, &Settings::default()).unwrap();
    save(&path, &s).unwrap();
    assert!(s == serde_json::from_slice::<Settings>(&fs::read(&path).unwrap()).unwrap());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[tokio::test]
async fn fullscreen_uses_observed_state_and_ignores_repeated_f11() {
    let initial = initial_viewport();
    assert_eq!(initial.fullscreen, Some(false));
    assert_eq!(initial.decorations, Some(true));
    assert!(initial.inner_size.is_none());
    assert_eq!(initial.maximized, Some(true));
    let server = site::State::laptop(4173, "test".into()).unwrap();
    let (_tx, rx) = tokio::sync::mpsc::channel(10);
    let ctx = egui::Context::default();
    let mut app = Dashboard::new(&ctx, server, rx, None);
    let mut run = |fullscreen, key| {
        let mut input = egui::RawInput {
            screen_rect: Some(area(0., 0., 1250., 810.)),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .fullscreen = Some(fullscreen);
        if let Some((key, repeat)) = key {
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat,
                modifiers: egui::Modifiers::NONE,
            });
        }
        let out = ctx.run(input, |ctx| app.render(ctx));
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .find_map(|cmd| {
                if let egui::ViewportCommand::Fullscreen(v) = cmd {
                    Some(*v)
                } else {
                    None
                }
            })
    };
    assert_eq!(run(false, None), None);
    assert_eq!(run(false, Some((egui::Key::Escape, false))), None);
    // The host can decline or externally leave fullscreen.
    assert_eq!(run(false, Some((egui::Key::F11, false))), Some(true));
    assert_eq!(run(true, Some((egui::Key::F11, true))), None);
    assert_eq!(run(true, Some((egui::Key::Escape, false))), Some(false));
}

fn sample(t: f64, x: f64) -> Observation {
    Observation::Frame {
        stamp: Stamp {
            width: 640,
            height: 360,
            captured_at: t,
            epoch: 2,
        },
        result: Some(Ball {
            x,
            y: 0.18,
            r: 0.02,
            confidence: 0.7,
            hit: false,
            hit_time: None,
        }),
        stats: None,
    }
}

#[test]
fn warn_on_persistent_blue_patch_or_missing_poses() {
    let mut cam = Camera::default();
    for n in 0..=50 {
        let t = 10000. + n as f64 * 100.;
        cam.observe(&sample(t, 0.978), t, t);
    }
    assert!(cam.warning(15020.).unwrap().contains("Fixed"));
    cam.observe(&sample(15060., 0.71), 15070., 15070.);
    assert!(cam.warning(15070.).unwrap().contains("Ball only"));
    cam.pose = 15060.;
    assert!(cam.warning(15090.).is_none());
}

#[test]
fn frame_timing_separates_queue_and_resets_after_reconnect() {
    let mut camera = Camera::default();
    let mut frame = sample(1000., 0.4);
    if let Observation::Frame { stats, .. } = &mut frame {
        *stats = Some(crate::packets::Stats {
            wasm: true,
            frame_ms: 3.,
            readback_ms: Some(2.),
            pose_ms: 150.,
            fps: 30.,
            pose_fps: 6.,
            send_age_ms: Some(47.),
            capture_time_available: Some(true),
        });
    }
    camera.observe(&frame, 1055., 1060.);
    assert_eq!(camera.timing.age, 60.);
    assert_eq!(camera.timing.queued, 5.);
    assert_eq!(camera.timing.transit, Some(8.));
    camera.observe(&frame, 1045., 1050.);
    assert_eq!(camera.timing.transit, None);
    camera.observe(&sample(1033., 0.4), 1088., 1093.);
    assert_eq!(camera.timing.observed, 3);
    camera.observe(&sample(3100., 0.4), 3099., 3099.);
    assert_eq!(camera.timing.age, 0.);
    assert_eq!(camera.timing.observed, 1);
    assert_eq!(camera.timing.before_send, None);
}

#[tokio::test]
async fn add_phone_opens_pairing_directly_beside_every_camera_count() {
    let server = site::State::laptop(4173, "test".into()).unwrap();
    let (_tx, rx) = tokio::sync::mpsc::channel(10);
    let ctx = egui::Context::default();
    let mut app = Dashboard::new(&ctx, server, rx, None);
    for count in 0u32..=5 {
        app.board.paused = count % 2 == 1;
        app.board.can_undo = count % 2 == 1;
        if count > 0 {
            let camera = app.board.cameras.entry(count).or_default();
            camera.name = format!("Phone {count}");
        }
        for size in [vec2(880., 590.), vec2(1250., 810.), vec2(2560., 1440.)] {
            app.dialog = None;
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            let mut add = Rect::NOTHING;
            for pressed in [None, Some(true), Some(false)] {
                let mut input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                if let Some(pressed) = pressed {
                    let pos = add.center();
                    input.events.push(egui::Event::PointerMoved(pos));
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            app.page(ui, now_ms());
                            let rect =
                                |name| ctx.read_response(ui.make_persistent_id(name)).unwrap().rect;
                            assert!((rect("mute").size() - rect("pause").size()).length() < 0.01);
                            assert!((rect("reset").width() - rect("hand").width()).abs() < 0.01);
                            assert!((rect("mute").left() - rect("reset").left()).abs() < 0.01);
                            assert!((rect("pause").right() - rect("hand").right()).abs() < 0.01);
                            assert!(rect("mute").right() < rect("pause").left());
                            assert!(rect("reset").right() < rect("floor").left());
                            assert!(rect("floor").right() < rect("hand").left());
                            assert!(rect("mute").bottom() < rect("floor").top());
                            add = ctx
                                .read_response(ui.make_persistent_id("add-phone"))
                                .unwrap()
                                .rect;
                            assert!(
                                screen.contains_rect(add)
                                    && add.width() >= 130.
                                    && add.height() >= 42.
                            );
                            let laptop = rect("laptop");
                            assert!(screen.contains_rect(laptop) && !add.intersects(laptop));
                            assert!((laptop.size() - add.size()).length() < 0.01);
                            assert!(laptop.width() >= 166.);
                            let (caption, font) = if laptop.width() < 200. {
                                ("Start webcam", 14.)
                            } else {
                                ("Start laptop camera", 15.)
                            };
                            let title =
                                ui.painter()
                                    .layout_no_wrap(caption.into(), bold(font), WHITE);
                            assert!(title.size().x + font * 1.8 + 8. <= laptop.width());
                            for id in 1..=count.min(4) {
                                let tile = ctx
                                    .read_response(ui.make_persistent_id(("view", id)))
                                    .unwrap()
                                    .rect;
                                assert!(!add.intersects(tile) && !laptop.intersects(tile));
                                assert!(tile.width() >= 78.);
                            }
                        });
                });
            }
            assert!(app.dialog == Some(Dialog::Pair));
        }
    }
}

fn label(frame: &egui::FullOutput, text: &str) -> Rect {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == text => {
                Some(Rect::from_min_size(t.pos, t.galley.size()))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing control {text}"))
}

fn click(pos: Pos2, pressed: bool) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

#[tokio::test]
async fn teaching_is_visible_at_minimum_width_and_opening_it_never_enables_capture() {
    let server = site::State::laptop(4173, "test".into()).unwrap();
    let (_tx, rx) = tokio::sync::mpsc::channel(10);
    let ctx = egui::Context::default();
    let mut app = Dashboard::new(&ctx, server, rx, None);
    let root = std::env::temp_dir().join(format!("quick-panel-{}", getrandom::u64().unwrap()));
    app.quick = teaching::Quick::new(root.clone());
    let screen = area(0., 0., 880., 590.);
    let draw = |app: &mut Dashboard, events| {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    if app.dialog != Some(Dialog::Replay) {
                        app.page(ui, now_ms());
                    }
                });
            app.dialogs(ctx, now_ms());
        })
    };
    app.board.recording = Some(now_ms());
    app.board.microphone = Mic::Live;
    app.board.samples.remaining = Some(Duration::from_secs(30));
    let active = draw(&mut app, vec![]);
    let indicator = label(&active, "Samples on");
    assert!(indicator.left() > 176.);
    assert!(indicator.right() < label(&active, "Cameras").left());
    app.dialog = Some(Dialog::Replay);
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let replay = draw(&mut app, vec![]);
    let indicator = label(&replay, "Samples on");
    assert!(indicator.left() > label(&replay, "Replay").right());
    assert!(indicator.right() < label(&replay, "Calibrate room").left());
    app.dialog = None;
    app.board = Snapshot::default();
    draw(&mut app, vec![]);
    let dashboard = draw(&mut app, vec![]);
    let open = label(&dashboard, "Teaching").center();
    for pressed in [true, false] {
        draw(&mut app, click(open, pressed));
    }
    assert!(app.dialog == Some(Dialog::Teaching));
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let panel = draw(&mut app, vec![]);
    for item in [
        "Check a score after you play",
        "Review a clip",
        "More ways to teach",
    ] {
        assert!(screen.contains_rect(label(&panel, item)), "Missing {item}");
    }
    assert!(
        !panel
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if matches!(t.galley.text(), "Train" | "Expert review" | "Allow image samples")))
    );
    let advanced = label(&panel, "More ways to teach").center();
    for pressed in [true, false] {
        draw(&mut app, click(advanced, pressed));
    }
    for _ in 0..15 {
        draw(&mut app, vec![]);
    }
    let panel = draw(&mut app, vec![]);
    for item in [
        "Improve scoring",
        "Record a round",
        "Find the ball",
        "Check replays",
    ] {
        assert!(screen.contains_rect(label(&panel, item)));
    }
    let consent = label(&panel, "Find the ball").center();
    for pressed in [true, false] {
        draw(&mut app, click(consent, pressed));
    }
    for _ in 0..5 {
        draw(&mut app, vec![]);
    }
    let panel = draw(&mut app, vec![]);
    for item in ["Start laptop camera", "Back"] {
        assert!(screen.contains_rect(label(&panel, item)));
    }
    assert!(
        !panel
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if matches!(t.galley.text(), "Mark a photo" | "Compare detectors" | "Save samples")))
    );
    let press = |app: &mut Dashboard, name: &str| {
        for _ in 0..4 {
            draw(app, vec![]);
        }
        let frame = draw(app, vec![]);
        let rect = label(&frame, name);
        assert!(
            screen.contains_rect(rect),
            "{name} at {rect:?} outside screen"
        );
        for pressed in [true, false] {
            draw(app, click(rect.center(), pressed));
        }
    };
    press(&mut app, "Back");
    let burst = root.join("bursts/example");
    fs::create_dir_all(&burst).unwrap();
    fs::write(burst.join("burst.json"), "{}").unwrap();
    press(&mut app, "Find the ball");
    for _ in 0..5 {
        draw(&mut app, vec![]);
    }
    let panel = draw(&mut app, vec![]);
    for item in [
        "Mark a photo",
        "Compare detectors",
        "Collect more",
        "Open samples",
    ] {
        assert!(screen.contains_rect(label(&panel, item)));
    }
    press(&mut app, "Collect more");
    app.board.cameras.entry(0).or_default().frame = now_ms();
    for _ in 0..5 {
        draw(&mut app, vec![]);
    }
    assert!(screen.contains_rect(label(&draw(&mut app, vec![]), "Save samples")));
    press(&mut app, "Back");
    press(&mut app, "Back");
    app.settings.team = false;
    press(&mut app, "Record a round");
    press(&mut app, "Switch to Team");
    app.board.cameras.get_mut(&0).unwrap().frame = now_ms();
    for _ in 0..5 {
        draw(&mut app, vec![]);
    }
    assert!(screen.contains_rect(label(&draw(&mut app, vec![]), "Record & review")));
    let mut live = app.worker.live.lock().unwrap();
    assert!(live.capture.is_none());
    assert!(live.record_lesson().is_err());
    assert!(live.snapshot(now_ms()).0.samples.remaining.is_none());
    drop(live);

    // Click through an actual check, a correction and a removal. No real
    // feedback file or video, keyboard interaction, or camera is involved.
    app.dialog = None;
    app.board.teachable = Some(crate::quick::Round {
        id: 21,
        score: 6,
        alternatives: [6, 5, 6, 6],
    });
    press(&mut app, "Check score · 6");
    press(&mut app, "Yes, that's right");
    assert_eq!(app.quick.actual(21), Some(6));
    press(&mut app, "Edit");
    press(&mut app, "−");
    press(&mut app, "Save correction");
    assert_eq!(app.quick.actual(21), Some(5));
    press(&mut app, "Remove answer");
    assert_eq!(app.quick.actual(21), None);
    press(&mut app, "+");
    app.board.teachable = Some(crate::quick::Round {
        id: 22,
        score: 3,
        alternatives: [3; 4],
    });
    press(&mut app, "Yes, that's right");
    press(&mut app, "Done");
    assert_eq!(
        crate::quick::Feedback::load(&root).unwrap().actual(22),
        Some(3)
    );
    assert!(app.dialog.is_none());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn laptop_start_stays_available_with_phones_and_cancel_ignores_late_results() {
    let server = site::State::laptop(4173, "test".into()).unwrap();
    let (_tx, rx) = tokio::sync::mpsc::channel(10);
    let ctx = egui::Context::default();
    let mut app = Dashboard::new(&ctx, server, rx, None);
    app.settings.video_device.clear();
    let draw = |app: &mut Dashboard, events| {
        let input = egui::RawInput {
            screen_rect: Some(area(0., 0., 880., 590.)),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            if app.dialog.is_some() {
                app.dialogs(ctx, now_ms());
            } else {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| app.page(ui, now_ms()));
            }
        })
    };
    for id in 1..=3 {
        let phone = app.board.cameras.entry(id).or_default();
        phone.frame = now_ms();
        phone.name = format!("Phone {id}");
    }
    for dialog in [None, Some(Dialog::Cameras)] {
        app.dialog = dialog;
        // Simulate a slow DirectShow enumeration without opening hardware.
        let (tx, rx) = mpsc::channel();
        app.inputs.scan = Some(rx);
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        let before = draw(&mut app, vec![]);
        let (start, stop) = if dialog.is_some() {
            ("Start laptop camera", "Stop laptop camera")
        } else {
            ("Start webcam", "Stop webcam")
        };
        let pos = label(&before, start).center();
        for pressed in [true, false] {
            draw(&mut app, click(pos, pressed));
        }
        assert!(app.inputs.start_when_ready);
        let opening = draw(&mut app, vec![]);
        assert!(label(&opening, "Cancel start").center().distance(pos) < 0.1);
        for pressed in [true, false] {
            draw(&mut app, click(pos, pressed));
        }
        tx.send(Ok(vec!["Test webcam".into()])).unwrap();
        assert!(app.inputs.poll_start().is_none());
        assert_eq!(app.inputs.names, ["Test webcam"]);
        assert!(app.worker.live.lock().unwrap().capture.is_none());
        let cam = app.board.cameras.entry(0).or_default();
        cam.name = "Laptop".into();
        cam.frame = now_ms();
        let started = draw(&mut app, vec![]);
        assert!(label(&started, stop).center().distance(pos) < 0.1);
        assert_eq!(label(&before, "Add phone"), label(&started, "Add phone"));
        app.board.cameras.remove(&0);
    }
}

#[test]
fn automatic_input_opens_only_the_first_camera_after_a_requested_scan() {
    let mut inputs = CameraInputs::default();
    for (result, expected) in [
        (
            Ok(vec!["Integrated".to_owned(), "USB".to_owned()]),
            Some("Integrated"),
        ),
        (Ok(vec![]), None),
        (Err("No FFmpeg".to_owned()), None),
    ] {
        let (tx, rx) = mpsc::channel();
        inputs.start_when_ready = true;
        inputs.scan = Some(rx);
        assert!(inputs.poll_start().is_none());
        tx.send(result).unwrap();
        assert_eq!(inputs.poll_start().as_deref(), expected);
        assert!(!inputs.start_when_ready && inputs.scan.is_none());
        assert_eq!(inputs.error.is_some(), expected.is_none());
        assert!(inputs.poll_start().is_none());
    }
}

#[tokio::test]
async fn toggling_sound_keeps_the_adjacent_button_in_place() {
    let server = site::State::laptop(4173, "test".into()).unwrap();
    let (_tx, rx) = tokio::sync::mpsc::channel(10);
    let ctx = egui::Context::default();
    let mut app = Dashboard::new(&ctx, server, rx, None);
    let draw = |app: &mut Dashboard, events| {
        let input = egui::RawInput {
            screen_rect: Some(area(0., 0., 880., 590.)),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            if app.dialog.is_some() {
                app.dialogs(ctx, now_ms());
            } else {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| app.page(ui, now_ms()));
            }
        })
    };

    for (dialog, neighbor) in [(None, "Pause"), (Some(Dialog::Audio), "Test score")] {
        app.dialog = dialog;
        app.settings.muted = false;
        // Let the modal complete its sizing pass before measuring it.
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        let before = draw(&mut app, vec![]);
        let pos = label(&before, "Sound on").center();
        for pressed in [true, false] {
            draw(&mut app, click(pos, pressed));
        }
        assert!(app.settings.muted);
        let after = draw(&mut app, vec![]);
        assert!(label(&after, "Muted").right() < label(&after, neighbor).left());
        assert!(
            label(&before, neighbor)
                .center()
                .distance(label(&after, neighbor).center())
                < 0.01
        );
    }
}

#[tokio::test]
async fn shortcut_can_be_approved_from_dashboard_and_camera_dialogs() {
    use axum::{body::Body, extract::ConnectInfo, http::Request};
    use tower::ServiceExt;
    let dir = std::env::temp_dir().join(format!("jonglage-approve-ui-{}", std::process::id()));
    let host: std::net::SocketAddrV4 = "127.0.0.1:4174".parse().unwrap();
    let mut server = site::State::laptop(4173, "test".into()).unwrap();
    let path = dir.join("identity.json");
    server.identity = Some(Arc::new(
        crate::identity::Identity::load(&path, *host.ip(), true).unwrap(),
    ));
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
    server.pairing.url = Some("https://127.0.0.1:4174/phone.html#test".into());
    let phones = server.for_phone(host);
    let request = |i| {
        site::router(phones.clone()).oneshot(
            Request::post("/api/device?id=1234567890abcdef1234567890abcdef")
                .extension(ConnectInfo(
                    format!("192.0.2.{i}:53781")
                        .parse::<std::net::SocketAddr>()
                        .unwrap(),
                ))
                .header("Host", host.to_string())
                .header("Origin", format!("https://{host}"))
                .header("Authorization", format!("Request {i:032x}"))
                .body(Body::empty())
                .unwrap(),
        )
    };
    let (_tx, rx) = tokio::sync::mpsc::channel(10);
    let ctx = egui::Context::default();
    let mut app = Dashboard::new(&ctx, server, rx, None);
    for (i, dialog) in [
        None,
        Some(Dialog::Cameras),
        Some(Dialog::Camera(1)),
        Some(Dialog::Pair),
    ]
    .into_iter()
    .enumerate()
    {
        app.dialog = dialog;
        assert_eq!(request(i).await.unwrap().status(), 202);
        let mut pos = Pos2::ZERO;
        for pressed in [None, None, None, Some(true), Some(false)] {
            let input = egui::RawInput {
                screen_rect: Some(area(0., 0., 880., 590.)),
                events: pressed.map_or_else(Vec::new, |down| click(pos, down)),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| app.render(ctx));
            if pressed == Some(true) {
                assert!(label(&out, "Allow phone").contains(pos));
            } else if pressed.is_none() && out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Allow phone")) {
                pos = label(&out, "Allow phone").center();
            }
        }
        assert!(app.dialog == dialog);
        assert_eq!(request(i).await.unwrap().status(), 204);
    }
}

#[tokio::test]
async fn four_feeds_reach_referee_without_rendering_and_dialogs_draw() {
    let mut server = site::State::laptop(4173, "test".into()).unwrap();
    server.pairing.url = Some("https://127.0.0.1:4174/phone.html#test".into());
    let (tx, rx) = tokio::sync::mpsc::channel(256);
    let ctx = egui::Context::default();
    let mut app = Dashboard::new(&ctx, server, rx, None);
    assert!(!app.fullscreen);
    // Keep synthetic camera observations out of the user's recordings.
    app.settings.auto_tracking = false;
    app.worker
        .live
        .lock()
        .unwrap()
        .configure(&app.settings, now_ms());
    for i in 1..=4 {
        tx.try_send(NativeEvent::Peer {
            id: i.to_string(),
            name: format!("Phone {i}"),
            connected: true,
        })
        .unwrap();
    }
    let start = now_ms();
    for frame in 0..30 {
        for i in 1..=4 {
            let time = start - 60. - (29 - frame) as f64 * 33.;
            tx.try_send(NativeEvent::Observation {
                id: i.to_string(),
                observation: sample(time, 0.55),
                received_at: now_ms(),
            })
            .unwrap();
        }
    }
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let cameras = app.worker.live.lock().unwrap().snapshot(now_ms()).0.cameras;
            if cameras.len() == 4 && cameras.values().all(|c| c.timing.observed == 30) {
                eprintln!(
                    "120 observations reached the referee in {:.2} ms before first paint",
                    now_ms() - start
                );
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    for dialog in [
        None,
        Some(Dialog::Cameras),
        Some(Dialog::Room),
        Some(Dialog::Pair),
        Some(Dialog::Camera(1)),
        Some(Dialog::Audio),
        Some(Dialog::Recording),
        Some(Dialog::Teaching),
        Some(Dialog::Replay),
        Some(Dialog::History),
        Some(Dialog::Help),
    ] {
        app.dialog = dialog;
        for size in [vec2(880., 590.), vec2(1250., 810.)] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| app.render(ctx));
            assert!(
                !ctx.tessellate(output.shapes, output.pixels_per_point)
                    .is_empty()
            );
        }
    }
    assert!(app.qr.is_some());
    assert!(app.worker.live.lock().unwrap().capture.is_none());
}
