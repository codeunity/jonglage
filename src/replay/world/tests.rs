use super::*;
use crate::packets::Point;
use serde_json::json;

fn lens(x: f64) -> Arc<Lens> {
    Arc::new(Lens {
        width: 1280,
        height: 720,
        fx: 820.,
        fy: 820.,
        cx: 640.,
        cy: 360.,
        distortion: [0.; 5],
        rotation: [[1., 0., 0.], [0., -1., 0.], [0., 0., -1.]],
        translation: [-x, 1.3, 4.],
    })
}
fn image(l: &Lens, p: V) -> [f64; 3] {
    let [x, y, z] = add(l.rotation.map(|r| dot(r, p)), l.translation);
    [
        (l.fx * x / z + l.cx) / 1280.,
        (l.fy * y / z + l.cy) / 720.,
        l.fx * BALL_RADIUS as f64 / z / 1280.,
    ]
}
fn stamp(t: f64) -> Stamp {
    Stamp {
        width: 480,
        height: 270,
        epoch: 1,
        captured_at: t,
    }
}
fn obs(l: &Lens, t: f64, p: Option<V>) -> Observation {
    Observation::Frame {
        stamp: stamp(t),
        stats: None,
        result: p.map(|p| {
            let [x, y, r] = image(l, p);
            Ball {
                x,
                y,
                r,
                confidence: 0.97,
                hit: false,
                hit_time: None,
            }
        }),
    }
}
fn player(l: &Lens, id: i64, x: f64, shirt: Option<[f64; 3]>) -> Player {
    let mut landmarks = vec![
        Point {
            x: 0.,
            y: 0.,
            z: None,
            visibility: 0.
        };
        33
    ];
    for (i, y, w) in [
        (11, 1.48, 0.2),
        (23, 0.97, 0.13),
        (25, 0.53, 0.13),
        (27, 0.07, 0.12),
        (31, 0.035, 0.12),
    ] {
        for j in 0..2 {
            let [u, v, _] = image(l, [x + (2. * j as f64 - 1.) * w, y, 0.]);
            landmarks[i + j] = Point {
                x: u,
                y: v,
                z: Some(0.),
                visibility: 1.,
            };
        }
    }
    Player {
        id,
        shirt,
        appearance: None,
        landmarks,
    }
}
#[test]
fn room_plan_origin_and_clock_wall_agree_with_the_a4_arrow() {
    let c = clip("Test");
    let r = c.room.unwrap();
    for (p, q) in [
        ([0., 0., 0.], [0.75, 0., -1.9]),
        ([0., 1., -1.9], [0.75, 1., 0.]),
    ] {
        assert!(distance(stage(p).map(f64::from), r.point(q).map(f64::from)) < 1e-5);
    }
}
#[test]
fn timed_rays_recover_a_moving_ball_reject_false_blobs_and_expire() {
    let mut w = World::default();
    let mut c = clip("Live");
    let f = |t: f64| {
        [
            0.4 + t * 0.0007,
            1. + 2. * t / 1000. - 4.905 * (t / 1000.).powi(2),
            -0.8 * t / 1000.,
        ]
    };
    for i in 0..33 {
        for (id, x) in [-1.4, 1.25, 0.4, -0.75].into_iter().enumerate() {
            let l = lens(x);
            let t = i as f64 * STEP + id as f64 * 7.;
            let p = if i >= 16 {
                None
            } else if id == 2 {
                Some([-1.1, 1.55, 0.2])
            } else {
                Some(f(t))
            };
            w.push(id as u32, &obs(&l, t, p), Some(l), t + 32.);
            w.draw(&mut c, t + 32., true);
        }
    }
    assert!(c.frames.len() >= 20);
    for a in c.frames.iter().take(14).skip(1) {
        let [x, y, z, _] = a.ball.unwrap();
        assert_eq!(a.views.active().collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert_eq!(a.views.ball().collect::<Vec<_>>(), [0, 1, 3]);
        assert!(
            !a.ball_estimated
                && distance([x as f64, y as f64, z as f64], stage(f(a.t)).map(f64::from)) < 0.035,
            "bad estimate at {}ms: {:?}",
            a.t,
            a.ball
        );
    }
    assert!(
        c.frames
            .iter()
            .any(|f| f.ball_estimated && f.views.ball().next().is_none())
    );
    assert!(c.frames.back().unwrap().ball.is_none());
    assert_eq!(c.frames.back().unwrap().views.ball().count(), 0);
}

#[test]
fn room_reports_pose_support_separately_from_idle_and_ball_only_feeds() {
    let mut w = World::default();
    let mut c = clip("Recording");
    // Sparse IDs and a camera without a valid profile. After a short
    // gap a held figure should remain drawn without claiming fresh views.
    for (id, x) in [(0, -1.25), (6, 1.3), (87, 0.65), (202, -0.5), (309, 0.)] {
        let l = lens(x);
        let calibration = (id != 309).then(|| l.clone());
        let ball = (id == 0 || id == 6).then_some([0., 1., 0.]);
        w.push(id, &obs(&l, 0., ball), calibration.clone(), 10.);
        let mut p = player(&l, 4, 0., None);
        if id == 202 {
            for joint in &mut p.landmarks {
                joint.visibility = 0.;
            }
        }
        let players = if id == 6 { vec![] } else { vec![p] };
        w.push(
            id,
            &Observation::Pose {
                stamp: stamp(0.),
                players,
            },
            calibration,
            12.,
        );
    }
    let l = lens(-1.25);
    w.push(0, &obs(&l, 400., None), Some(l), 420.);
    w.draw(&mut c, 800., false);
    let start = &c.frames[0];
    assert_eq!(start.views.active().collect::<Vec<_>>(), [0, 6, 87, 202]);
    assert_eq!(start.views.ball().collect::<Vec<_>>(), [0, 6]);
    assert_eq!(start.views.people().collect::<Vec<_>>(), [0, 87]);
    assert_eq!(start.views.paired, 1);
    assert_eq!(start.views.single, 0);
    assert_eq!(start.views.joints.iter().sum::<u16>(), JOINTS.len() as u16);
    assert!(start.views.joints[2] > 0);
    assert!(start.views.detections().eq([0, 6]));
    assert_eq!(c.frames[1].views.paired, 1);
    assert_eq!(c.frames[1].views.joints, [0; 3]);
    assert_eq!(c.frames[1].views.people().collect::<Vec<_>>(), [0, 87]);
    let held = c.frames.back().unwrap();
    assert!(!held.players.is_empty());
    assert_eq!(held.views.active().collect::<Vec<_>>(), [0]);
    assert_eq!(held.views.people().count(), 0);
    assert_eq!(held.views.paired + held.views.single, 0);
    assert_eq!(held.views.ball().count(), 0);
}

#[test]
fn recovered_room_waits_for_a_pair_then_can_follow_one_view() {
    let mut w = World::default();
    let mut c = clip("Recording");
    c.estimated = true;
    for i in 0..=17 {
        let t = f64::from(i * 100);
        for (id, x) in [(0, -1.25), (1, 1.25)] {
            let l = lens(x);
            let mut players = vec![player(&l, 1, 0., None)];
            if id == 0 {
                // This other detection has no matching view.
                players.push(player(&l, 2, 0.93, None));
            } else if !(3..=6).contains(&i) {
                players.clear();
            }
            let pose = Observation::Pose {
                stamp: stamp(t),
                players,
            };
            w.push(id, &pose, Some(l), t + 10.);
        }
        w.draw(&mut c, t + 10., false);
    }
    w.draw(&mut c, 1700. + ARCHIVE_DELAY, false);
    assert!(c.frames[0].players.is_empty());
    let paired = &c.frames[12];
    assert_eq!(paired.players.len(), 1);
    assert!(paired.views.people().eq([0, 1]));
    assert_eq!(paired.views.paired, 1);
    let last = c.frames.back().unwrap();
    assert!(last.views.people().eq([0]));
    assert_eq!(last.views.paired, 0);
    assert_eq!(last.views.single, 1);
    assert_eq!(last.players.len(), 1);
    assert_eq!(last.players[0].id, paired.players[0].id);
    assert!(c.checks.is_empty());
}

// Keep the torso visible and the two cameras synchronized. Only the left
// ankle is lost, displaced, or later recovered.
fn push_ankle(w: &mut World, t: f64, ankle: Option<f64>, squat: f64) {
    for (id, x) in [(0, -1.25), (1, 1.25)] {
        let l = lens(x);
        let mut p = player(&l, 1, 0., None);
        for i in [11, 12, 23, 24] {
            p.landmarks[i].y += squat * l.fy / 4. / 720.;
        }
        if let Some(y) = ankle {
            p.landmarks[27].y = image(&l, [-0.12, y, 0.])[1];
        } else {
            p.landmarks[27].visibility = 0.;
        }
        w.push(
            id,
            &Observation::Pose {
                stamp: stamp(t),
                players: vec![p],
            },
            Some(l),
            t + 10.,
        );
    }
}

fn ankle_at(w: &mut World, t: f64) -> (Skeleton, Views) {
    let mut views = Views::new(&w.cameras);
    let mut people = w.bodies.sample(t, &w.cameras, &mut views, true);
    assert_eq!(people.len(), 1);
    assert_eq!(views.paired, 1);
    (people.pop().unwrap(), views)
}

fn sample_ankle(w: &mut World, t: f64, ankle: Option<f64>, squat: f64) -> (Skeleton, Views) {
    push_ankle(w, t, ankle, squat);
    ankle_at(w, t)
}

#[test]
fn resampling_the_same_scan_cannot_confirm_a_jump() {
    let mut w = World::default();
    let (seed, full) = sample_ankle(&mut w, 0., Some(0.07), 0.);
    let (_, held) = sample_ankle(&mut w, STEP, Some(0.87), 0.);
    push_ankle(&mut w, 7. * STEP, Some(0.87), 0.);
    for i in [2., 3.] {
        let (p, views) = ankle_at(&mut w, i * STEP);
        assert_eq!(p.k[27], seed.k[27]);
        assert_eq!(views.joints, held.joints);
    }
    let (p, views) = ankle_at(&mut w, 5. * STEP);
    assert!(p.k[27].unwrap()[1] > 0.1);
    assert_eq!(views.joints, full.joints);
}

#[test]
fn a_fast_paired_kick_is_not_treated_as_a_depth_jump() {
    let mut w = World::default();
    let (_, full) = sample_ankle(&mut w, 0., Some(0.07), 0.);
    let mut highest = 0.0_f32;
    for (i, y) in [
        0.2, 0.36, 0.52, 0.67, 0.78, 0.8, 0.71, 0.57, 0.4, 0.22, 0.07,
    ]
    .into_iter()
    .enumerate()
    {
        let (p, views) = sample_ankle(&mut w, STEP * (i + 1) as f64, Some(y), 0.);
        highest = highest.max(p.k[27].unwrap()[1]);
        assert_eq!(views.joints, full.joints);
    }
    assert!(highest > 0.72);
}

#[test]
fn rejected_ankle_needs_confirmation_and_can_recover_from_a_bad_seed() {
    let mut w = World::default();
    let (seed, full) = sample_ankle(&mut w, 0., Some(0.86), 0.);
    let (first, held) = sample_ankle(&mut w, STEP, Some(0.07), 0.);
    assert_eq!(first.k[27], seed.k[27]);
    assert_eq!(held.joints[2] + 1, full.joints[2]);
    assert_eq!(held.joints[0], full.joints[0] + 1);
    let (confirmed, back) = sample_ankle(&mut w, 2. * STEP, Some(0.07), 0.);
    assert_eq!(back.joints, full.joints);
    assert!((0.75..0.81).contains(&confirmed.k[27].unwrap()[1]));
    for i in 3..=12 {
        let (p, v) = sample_ankle(&mut w, STEP * i as f64, Some(0.07), 0.);
        assert_eq!(p.id, seed.id);
        assert_eq!(v.joints, full.joints);
        if i == 12 {
            assert!((p.k[27].unwrap()[1] - 0.07).abs() < 0.01);
        }
    }
    let (spike, _) = sample_ankle(&mut w, 13. * STEP, Some(1.05), 0.);
    let (next, _) = sample_ankle(&mut w, 14. * STEP, Some(0.07), 0.);
    assert!(spike.k[27].unwrap()[1] < 0.08 && next.k[27].unwrap()[1] < 0.08);
}

#[test]
fn a_missing_ankle_respects_the_floor_and_expires_while_hips_keep_moving() {
    let mut w = World::default();
    let (seed, full) = sample_ankle(&mut w, 0., Some(0.05), 0.);
    for i in 1..=30 {
        let (p, views) = sample_ankle(&mut w, STEP * i as f64, None, 0.18);
        assert_eq!(p.id, seed.id);
        assert_eq!(views.joints[0], full.joints[0] + 1);
        if i <= 25 {
            assert!(p.k[27].unwrap()[1] >= 0.035);
        } else {
            assert!(p.k[27].is_none());
            assert!(p.k[28].is_some());
        }
    }
    let (back, v) = sample_ankle(&mut w, 31. * STEP, Some(0.61), 0.18);
    assert_eq!(back.id, seed.id);
    assert_eq!(v.joints, full.joints);
    assert!((back.k[27].unwrap()[1] - 0.61).abs() < 0.01);
}

#[test]
fn a_stalled_track_does_not_extend_a_missing_ankles_lifetime() {
    let mut w = World::default();
    let (seed, _) = sample_ankle(&mut w, 0., Some(0.07), 0.);
    let (last, _) = sample_ankle(&mut w, 740., None, 0.);
    assert!(last.k[27].is_some());
    for (t, visible) in [(849., true), (850., false), (1490., false)] {
        let mut views = Views::new(&w.cameras);
        let players = w.bodies.sample(t, &w.cameras, &mut views, true);
        assert_eq!(players.len(), 1);
        assert_eq!(players[0].id, seed.id);
        assert_eq!(players[0].k[27].is_some(), visible);
        assert!(players[0].k[28].is_some());
        assert_eq!(views.joints, [0; 3]);
    }
}

#[test]
fn recovered_room_rejects_crossing_hips_with_incompatible_shoulders() {
    let mut w = World::default();
    let mut c = clip("Recording");
    c.estimated = true;
    for (id, x) in [(0, -1.25), (1, 1.25)] {
        let l = lens(x);
        let mut p = player(&l, 1, 0., None);
        if id == 1 {
            for joint in &mut p.landmarks[11..=12] {
                joint.y += 0.09;
            }
        }
        let pose = Observation::Pose {
            stamp: stamp(0.),
            players: vec![p],
        };
        w.push(id, &pose, Some(l), 20.);
    }
    w.draw(&mut c, ARCHIVE_DELAY, false);
    assert!(c.frames[0].players.is_empty());
    assert!(c.frames[0].views.people().next().is_none());
}

#[test]
fn a_late_second_pose_cannot_claim_a_fit_it_missed() {
    let mut w = World::default();
    let mut c = clip("Live");
    let pose = |l: &Lens, t| Observation::Pose {
        stamp: stamp(t),
        players: vec![player(l, 4, 0., None)],
    };
    let (a, b) = (lens(-1.), lens(1.));
    w.push(0, &pose(&a, 100.), Some(a.clone()), 110.);
    w.push(0, &obs(&a, 200., None), Some(a), 240.);
    w.draw(&mut c, 420., true);
    assert!(c.frames[0].views.people().eq([0]));

    w.push(9, &pose(&b, 80.), Some(b.clone()), 430.);
    w.draw(&mut c, 455., true);
    assert!(c.frames[1].views.active().eq([0, 9]));
    assert!(c.frames[1].views.people().eq([0]));

    w.push(9, &pose(&b, 166.), Some(b), 460.);
    w.draw(&mut c, 500., true);
    assert!(c.frames[2].views.people().eq([0, 9]));
}

#[test]
fn camera_ids_clothing_and_missing_views_do_not_split_a_person_at_round_reset() {
    let mut w = World::default();
    let mut c = clip("Live");
    for i in 0..28 {
        for (id, x) in [-1., 1.].into_iter().enumerate() {
            let t = i as f64 * 100.;
            let l = lens(x);
            let mut s = stamp(t);
            if i >= 6 {
                s.epoch = 2;
            }
            let mut players = vec![
                player(
                    &l,
                    (id * 22 + if i < 6 { 1 } else { 8 }) as i64,
                    -0.42,
                    (i < 4).then_some([23., 100., 12.]),
                ),
                player(&l, 56, 0.55, None),
            ];
            if id == 1 {
                players.reverse();
            }
            if (5..11).contains(&i) && id == 0 {
                players.clear();
            }
            if i >= 13 {
                players.clear();
            }
            let o = Observation::Pose { stamp: s, players };
            w.push(id as u32, &o, Some(l), t + 85.);
            w.draw(&mut c, t + 85., true);
        }
    }
    let first = c.frames[0].players[0].id;
    for f in c.frames.iter().take_while(|f| f.t < 1260.) {
        assert_eq!(f.players.len(), 2, "time {}", f.t);
        let a = f.players.iter().find(|p| p.id == first).unwrap();
        assert_eq!(a.appearance.as_ref().unwrap().shirt, Some([23, 100, 12]));
        assert!(a.k[23].unwrap()[0] < 0.);
    }
    assert!(c.frames.back().unwrap().players.is_empty());
}
#[test]
fn single_view_predictions_can_never_trigger_shadow_counts() {
    let mut w = World::default();
    let mut c = clip("Live");
    for i in 0..40 {
        let t = i as f64 * STEP;
        let l = lens(-1.);
        let y = 0.1 + (i as f64 - 12.).abs() * 0.06;
        w.push(0, &obs(&l, t, Some([0., y, 0.])), Some(l), t + 20.);
        w.draw(&mut c, t + 20., true);
    }
    assert!(c.frames.iter().any(|f| f.ball_estimated));
    assert!(
        c.frames
            .iter()
            .filter(|f| f.ball_estimated)
            .all(|f| f.views.ball().eq([0]))
    );
    assert!(c.checks.is_empty());
}
#[test]
fn calibrated_take_and_live_agree_and_invalid_profiles_fail_closed() {
    let mut r = Replay::default();
    let mut log = String::new();
    for (i, x) in [-1., 1.].into_iter().enumerate() {
        log += &format!(
            "{}\n",
            json!({"type":"camera","camera":i,"sourceOrder":([81,0][i]),"name":"View","width":480,"height":270,"epoch":1,"calibrationV1": &*lens(x)})
        );
    }
    for i in 0..45 {
        for (id, x) in [-1., 1.].into_iter().enumerate() {
            let l = lens(x);
            let t = i as f64 * STEP;
            let o = obs(&l, t, Some([0., 0.09 + 0.071 * (i as f64 - 18.).abs(), 0.]));
            r.input([81, 0][id], "Test", &o, Some(l), t + 22.);
            let Observation::Frame { result, .. } = o else {
                unreachable!()
            };
            log += &format!(
                "{}\n",
                json!({"type":"ball","camera":id,"time":t,"at":t+22.,"value":result})
            );
        }
    }
    let replay = read_log(log.as_bytes()).unwrap();
    let live = &r.live[&ID];
    assert!(replay[0].fused && replay[0].frames.len() >= live.frames.len());
    for (f, g) in replay[0].frames.iter().zip(&live.frames) {
        assert!((f.t - g.t).abs() < 0.001);
        assert!((f.ball.unwrap()[1] - g.ball.unwrap()[1]).abs() < 0.001);
        assert_eq!(f.views, g.views);
        assert_eq!(f.views.ball().collect::<Vec<_>>(), [0, 81]);
    }
    assert_eq!(live.checks.len(), 1);
    assert_eq!(live.checks[0].kind, "floor");
    let bad = log.replace("\"width\":480", "\"width\":270");
    assert!(!read_log(bad.as_bytes()).unwrap().iter().any(|c| c.fused));
}
#[test]
fn consistent_shared_hits_align_clocks_but_one_anomaly_does_not() {
    let mut w = World::default();
    for n in 0..11 {
        for id in 0..2 {
            let t = 1000. + n as f64 * 500. + id as f64 * 23.;
            let l = lens(if id == 0 { -1. } else { 1. });
            let mut o = obs(&l, t, Some([0., 1., 0.]));
            if let Observation::Frame {
                result: Some(b), ..
            } = &mut o
            {
                b.hit = true;
            }
            w.push(id, &o, Some(l), t + 50.);
        }
        if n == 1 {
            assert_eq!(w.cameras[&1].offset, 0.);
        }
    }
    assert_eq!(w.cameras[&1].offset, -23.);
}

#[test]
fn calibrated_pose_sampling_smoothly_fills_between_matching_skeletons() {
    let mut w = World::default();
    let l = lens(0.);
    for (t, x) in [(0., -0.2), (250., 0.2)] {
        let o = Observation::Pose {
            stamp: stamp(t),
            players: vec![player(&l, 4, x, None)],
        };
        w.push(0, &o, Some(l.clone()), t + 20.);
    }
    let mid = w.cameras[&0].players_at(125.).unwrap().players;
    let expected = player(&l, 4, 0., None);
    assert!((mid[0].landmarks[23].x - expected.landmarks[23].x).abs() < 1e-6);
    assert!(w.cameras[&0].players_at(420.).is_none());
}
#[test]
fn short_single_camera_dropout_keeps_outfit_and_score_reset_keeps_person() {
    let mut r = Replay::default();
    let l = lens(0.);
    for (i, (t, visible)) in [
        (0., true),
        (200., false),
        (320., true),
        (800., true),
        (1600., false),
    ]
    .into_iter()
    .enumerate()
    {
        let mut s = stamp(t);
        if i >= 1 {
            s.epoch = 2
        }
        let players = if visible {
            vec![player(&l, 9, 0., (i == 0).then_some([10., 70., 210.]))]
        } else {
            vec![]
        };
        r.observe(0, "Laptop", &Observation::Pose { stamp: s, players });
        let p = &r.live[&0].poses.back().unwrap().1;
        if i == 4 {
            assert!(p.is_empty());
        } else {
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].color, Some(people::cloth([10, 70, 210])));
        }
    }
}

#[test]
#[ignore = "15 minutes of synthetic four-camera replay for throughput and bounded-history checks"]
fn fifteen_minute_room() {
    let mut r = Replay::default();
    let lenses = [-1.6, -0.65, 0.65, 1.6].map(lens);
    let mut times = Vec::new();
    let mut frames = 0;
    for i in 0..27000 {
        let start = std::time::Instant::now();
        for (j, l) in lenses.iter().enumerate() {
            let t = 1000. + i as f64 * STEP + j as f64 * 5.;
            let phase = (t / 500.).sin();
            let ball = if j == 0 && i % 10 < 7 {
                None
            } else {
                Some([phase * 0.75, 0.8 + 0.65 * (t / 200.).sin(), 0.45 * phase])
            };
            r.input(j as u32, "Test", &obs(l, t, ball), Some(l.clone()), t + 60.);
            if i % 3 == 0 {
                let t = t - 100.;
                let players = (0..4)
                    .map(|p| player(l, p, -1.05 + 0.65 * p as f64, None))
                    .collect();
                let pose = Observation::Pose {
                    stamp: stamp(t),
                    players,
                };
                r.input(j as u32, "Test", &pose, Some(l.clone()), t + 160.);
            }
        }
        times.push(start.elapsed().as_micros());
        if let Some(frame) = r.live[&ID].frames.back()
            && !frame.ball_estimated
            && frame.ball.is_some()
        {
            frames += 1;
        }
    }
    let clip = &r.live[&ID];
    assert!(clip.frames.len() <= 905 && r.live.len() == 5);
    assert!(frames > 26000);
    times.sort_unstable();
    println!(
        "4 cameras × 30 fps + 10 Hz poses, measured frames {frames}/27000, fusion and local clips per input batch p50 {} µs p95 {} µs p99 {} µs",
        times[13500], times[25650], times[26730]
    );
}

#[test]
fn drifting_third_lens_does_not_disable_the_remaining_pair() {
    let mut w = World::default();
    let mut c = clip("Live");
    for i in 0..65 {
        for (j, x) in [-1.4, 1.3, 0.2].into_iter().enumerate() {
            let l = lens(x);
            let t = i as f64 * STEP;
            let p = if j == 2 {
                [0.2, 1.52, 0.]
            } else {
                [0., 0.9, 0.]
            };
            w.push(j as u32, &obs(&l, t, Some(p)), Some(l), t + 30.);
            w.draw(&mut c, t + 30., true);
        }
    }
    assert!(c.drift && w.cameras[&2].suspect);
    assert!(!w.cameras[&0].suspect && !w.cameras[&1].suspect);
    let frame = c.frames.back().unwrap();
    assert_eq!(frame.views.active().collect::<Vec<_>>(), [0, 1]);
    assert_eq!(frame.views.ball().collect::<Vec<_>>(), [0, 1]);
    assert!(!frame.ball_estimated && (frame.ball.unwrap()[1] - 0.9).abs() < 0.02);
}

#[test]
fn single_source_still_ball_uses_a_bounded_range_anchor() {
    let mut w = World::default();
    let mut c = clip("Live");
    let l = lens(0.);
    for i in 0..55 {
        let t = i as f64 * STEP;
        let mut o = obs(&l, t, Some([if i < 36 { 0. } else { 0.15 }, 0.1, 0.]));
        if let Observation::Frame {
            result: Some(b), ..
        } = &mut o
        {
            b.r *= if i % 2 == 0 { 1.02 } else { 0.98 };
        }
        w.push(0, &o, Some(l.clone()), t + 20.);
        w.draw(&mut c, t + 20., true);
    }
    assert_eq!(c.frames[14].ball, c.frames[31].ball);
    assert!(c.frames[42].ball.unwrap()[0] > 0.12);
}
#[test]
fn room_starting_mid_session_leaves_the_full_recording_as_default() {
    let l = lens(0.);
    let mut log = String::new();
    for i in 0..70 {
        if i == 0 || i == 39 {
            log += &format!(
                "{}\n",
                json!({"type":"camera","camera":0,"sourceOrder":4,"width":480,"height":270,"name":"Phone","epoch":0,"calibrationV1":(i==39).then_some(&*l)})
            );
        }
        let t = i as f64 * STEP;
        log += &format!(
            "{}\n",
            json!({"type":"ball","camera":0,"time":t,"value":null})
        );
    }
    let clips = read_log(log.as_bytes()).unwrap();
    assert_eq!(clips.len(), 2);
    assert!(!clips[0].fused && clips[1].fused);
    assert_eq!(clips[0].frames.front().unwrap().t, 0.);
}
