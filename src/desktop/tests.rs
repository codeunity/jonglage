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
    assert_eq!(initial.fullscreen, Some(true));
    assert!(initial.inner_size.is_none());
    assert_ne!(initial.maximized, Some(true));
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
    assert_eq!(run(true, None), None);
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
async fn four_feeds_reach_referee_without_rendering_and_dialogs_draw() {
    let mut server = site::State::laptop(4173, "test".into()).unwrap();
    server.pairing.url = Some("https://127.0.0.1:4174/phone.html#test".into());
    let (tx, rx) = tokio::sync::mpsc::channel(256);
    let ctx = egui::Context::default();
    let mut app = Dashboard::new(&ctx, server, rx, None);
    assert!(app.fullscreen);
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
        Some(Dialog::Pair),
        Some(Dialog::Camera(1)),
        Some(Dialog::Audio),
        Some(Dialog::Replay),
        Some(Dialog::History),
        Some(Dialog::Device),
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
