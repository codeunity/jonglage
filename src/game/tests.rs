use super::*;

fn observation(t: f64, x: f64, y: f64, bottom: Option<f64>) -> Observation {
    Observation::Frame {
        stamp: Stamp {
            width: 480,
            height: 480,
            captured_at: t,
            epoch: 1,
        },
        result: Some(Ball {
            x,
            y,
            r: 0.022,
            confidence: 0.82,
            hit: bottom.is_some(),
            hit_time: bottom,
        }),
        stats: None,
    }
}

fn touch(game: &mut Game, id: u32, time: f64, x: f64) {
    for (delta, y) in [
        (-210., 0.27),
        (-130., 0.35),
        (-60., 0.44),
        (0., 0.55),
        (65., 0.42),
        (130., 0.31),
        (210., 0.2),
    ] {
        game.input(
            id,
            &observation(time + delta, x, y, (delta == 130.).then_some(time)),
        );
    }
}

#[test]
fn tracking_a_different_object_cannot_erase_a_pending_kick() {
    let mut game = Game::default();
    touch(&mut game, 0, 1000., 0.25);
    game.input(0, &observation(1240., 0.90, 0.72, None));
    game.advance(1400.);
    assert_eq!(game.score, 1);
    assert_eq!(game.calls[0].time, 1000.);
    assert!(!game.views[&0].flying(1000.));
}

fn empty(t: f64) -> Observation {
    let mut frame = observation(t, 0., 0., None);
    if let Observation::Frame { result, .. } = &mut frame {
        *result = None;
    }
    frame
}

#[test]
fn only_video_time_counts_toward_loss_even_after_sleep_or_reconnection() {
    let mut game = Game::default();
    touch(&mut game, 0, 1000., 0.25);
    game.advance(1400.);
    for i in 1..=10 {
        let t = 1210. + i as f64 * 100.;
        game.input(0, &empty(t));
        game.advance(t);
    }
    assert_eq!(game.loss_remaining(2210.), Some(2000.));
    game.advance(6000.);
    assert_eq!(game.loss_remaining(6000.), None);
    assert_eq!(game.score, 1);
    game.remove(0);
    game.input(1, &empty(20_000.));
    game.advance(20_000.);
    assert_eq!(game.loss_remaining(20_000.), Some(2000.));
    for i in 1..20 {
        let t = 20_000. + i as f64 * 100.;
        game.input(1, &empty(t));
        game.advance(t);
    }
    assert_eq!(game.score, 1);
    game.input(1, &empty(22_000.));
    game.advance(22_000.);
    assert_eq!(game.history, [1]);
    assert_eq!(game.score, 0);
    assert_eq!(game.calls.last().unwrap().kind, "lost");
}

#[test]
fn manually_started_round_only_times_out_with_live_video() {
    let mut game = Game::default();
    game.adjust(500., 1);
    game.advance(9000.);
    assert_eq!(game.score, 1);
    assert_eq!(game.loss_remaining(9000.), None);
    for i in 0..30 {
        let t = 10_000. + i as f64 * 100.;
        game.input(0, &empty(t));
        game.advance(t);
    }
    assert_eq!(game.score, 1);
    game.input(0, &empty(13_000.));
    game.advance(13_000.);
    assert_eq!(game.history, [1]);
    assert_eq!(game.calls.last().unwrap().kind, "lost");
}

#[test]
fn a_stationary_object_does_not_keep_the_score_alive() {
    let mut game = Game::default();
    touch(&mut game, 0, 1000., 0.25);
    game.advance(1400.);
    for i in 0..=32 {
        let t = 1500. + i as f64 * 100.;
        game.input(0, &observation(t, 0.7, 0.85, None));
        game.advance(t);
    }
    assert_eq!(game.history, [1]);
    assert_eq!(game.calls.last().unwrap().kind, "lost");
}

fn stop(game: &mut Game, y: f64) {
    for i in -3..=12 {
        let t = 1000. + i as f64 * 50.;
        game.input(0, &observation(t, 0.5, y + i.min(0) as f64 * 0.051, None));
        game.advance(t);
    }
}

#[test]
fn a_visible_stopped_ball_can_end_the_round_without_a_rebound_or_pose() {
    let mut game = Game {
        score: 6,
        ..Game::default()
    };
    stop(&mut game, 0.76);
    assert_eq!(game.score, 0);
    assert_eq!(game.history, [6]);
    assert_eq!(game.calls[0].kind, "floor");
    let mut game = Game {
        score: 6,
        ..Game::default()
    };
    stop(&mut game, 0.39);
    assert_eq!(game.score, 6);
}

#[test]
fn a_new_drop_after_reconnection_ends_a_manual_round_promptly() {
    let mut game = Game::default();
    game.adjust(100., 1);
    game.input(0, &empty(200.));
    game.remove(0);
    // The full descent and stop occur after a gap longer than the loss timer.
    for i in -3..=12 {
        let t = 10_000. + i as f64 * 50.;
        game.input(1, &observation(t, 0.5, 0.8 + i.min(0) as f64 * 0.051, None));
        game.advance(t);
    }
    assert_eq!(game.history, [1]);
    assert_eq!(game.calls.last().unwrap().kind, "floor");
    assert_eq!(game.score, 0);
}

#[test]
fn an_occlusion_is_not_a_stationary_landing() {
    let mut game = Game {
        score: 6,
        ..Game::default()
    };
    for (time, y) in [
        (730., 0.56),
        (810., 0.67),
        (890., 0.78),
        (1000., 0.89),
        (1390., 0.89),
    ] {
        game.input(0, &observation(time, 0.5, y, None));
        game.advance(time);
    }
    assert_eq!(game.score, 6);
}

#[test]
fn a_fast_overhead_reversal_sounds_once_without_ending_the_round() {
    let mut game = Game {
        score: 4,
        ..Game::default()
    };
    for id in 0..2 {
        for i in -3..=3 {
            let dt = i as f64 * 45.;
            game.input(
                id,
                &observation(
                    1000. + id as f64 * 35. + dt,
                    0.5,
                    0.075 + dt.abs() * 0.0007,
                    None,
                ),
            );
        }
    }
    game.advance(1500.);
    assert_eq!(game.score, 4);
    assert_eq!(game.calls.len(), 1);
    let call = game.calls[0];
    assert_eq!((call.kind, call.views, call.effect), ("ceiling", 2, None));
}

#[test]
fn a_delayed_pose_can_identify_a_downward_hand_swat() {
    let mut game = Game {
        score: 4,
        ..Game::default()
    };
    for i in -3..=3 {
        let dt = i as f64 * 45.;
        game.input(
            0,
            &observation(1000. + dt, 0.5, 0.20 + dt.abs() * 0.0007, None),
        );
    }
    game.advance(1160.);
    assert!(game.calls.is_empty());
    game.input(0, &player_pose(1010., 0.68, 0.56, &[(15, 0.5, 0.20)]));
    game.advance(1400.);
    assert_eq!(game.history, [4]);
    assert_eq!(game.calls[0].kind, "hand");
}

#[test]
fn an_unobstructed_high_arc_and_a_low_reversal_are_not_ceiling_hits() {
    for (height, speed) in [(0.055, 0.), (0.32, 0.0007)] {
        let mut game = Game {
            score: 4,
            ..Game::default()
        };
        for i in -5..=5 {
            let dt = i as f64 * 40.;
            game.input(
                0,
                &observation(
                    1000. + dt,
                    0.5,
                    height + dt.abs() * speed + dt * dt * 0.00000154,
                    None,
                ),
            );
        }
        game.advance(1500.);
        assert!(game.calls.is_empty());
    }
}

fn player_pose(time: f64, x: f64, hips: f64, extras: &[(usize, f64, f64)]) -> Observation {
    use crate::packets::Point;
    let mut landmarks = vec![
        Point {
            x,
            y: hips,
            visibility: 0.,
            z: None
        };
        33
    ];
    for (i, dx, dy) in [
        (11, -0.07, -0.20),
        (12, 0.07, -0.20),
        (23, -0.04, 0.),
        (24, 0.04, 0.),
        (25, -0.045, 0.13),
        (26, 0.045, 0.13),
        (27, -0.05, 0.27),
        (28, 0.05, 0.27),
    ] {
        landmarks[i] = Point {
            x: x + dx,
            y: hips + dy,
            visibility: 1.,
            z: None,
        };
    }
    for &(i, x, y) in extras {
        landmarks[i] = Point {
            x,
            y,
            visibility: 1.,
            z: None,
        };
    }
    Observation::Pose {
        stamp: Stamp {
            width: 480,
            height: 480,
            captured_at: time,
            epoch: 1,
        },
        players: vec![Player {
            id: 8,
            shirt: None,
            appearance: None,
            landmarks,
        }],
    }
}

#[test]
fn a_catch_needs_a_hand_confirmed_in_more_than_one_pose() {
    for held in [true, false] {
        let mut game = Game {
            score: 4,
            ..Game::default()
        };
        let pose = |t| player_pose(t, 0.68, 0.56, &[(15, 0.5, 0.43)]);
        game.input(0, &pose(1010.));
        if held {
            game.input(0, &pose(1440.));
        }
        stop(&mut game, 0.43);
        assert_eq!(game.calls.last().map(|c| c.kind), held.then_some("hand"));
        assert_eq!(game.score, if held { 0 } else { 4 });
    }
}

#[test]
fn direct_raised_hand_deflection_is_distinct_from_a_forearm_or_stale_pose() {
    for (pose, foul) in [
        (player_pose(1000., 0.68, 0.66, &[(15, 0.5, 0.55)]), true),
        (player_pose(820., 0.68, 0.66, &[(15, 0.5, 0.55)]), false),
        (
            player_pose(1000., 0.68, 0.66, &[(13, 0.6, 0.55), (15, 0.4, 0.55)]),
            false,
        ),
    ] {
        let mut game = Game {
            score: 4,
            ..Game::default()
        };
        game.input(0, &pose);
        touch(&mut game, 0, 1000., 0.5);
        game.advance(1500.);
        assert_eq!(game.calls[0].kind, if foul { "hand" } else { "count" });
        assert_eq!(game.score, if foul { 0 } else { 5 });
    }
}

#[test]
fn short_header_requires_a_real_pass_to_overrule_an_occluded_previous_player() {
    let trial = |side: bool, witnessed_kick: bool, stale: bool| {
        let mut game = Game {
            score: 2,
            team: true,
            last_time: Some(1000.),
            ..Default::default()
        };
        let sample = |t, x| Sample {
            t,
            x,
            y: 0.6,
            r: 0.022,
            confidence: 0.9,
        };
        game.locations.insert(0, sample(1000., 0.55));
        game.last.insert(
            0,
            Contact {
                id: 8,
                x: 0.5,
                scale: 0.2,
                part: "knee",
                distance: 1.2,
                raised: true,
                pose_time: 1000.,
                raised_palm: false,
                shirt: None,
            },
        );
        game.reports
            .insert(if witnessed_kick { 0 } else { 2 }, 1000.);
        if side {
            game.locations.insert(1, sample(1000., 0.2));
            let mut view = View::default();
            for dt in [0., 100., 200., 300., 400., 500., 600., 1100., 1180.] {
                view.path.push_back(sample(1000. + dt, 0.2 + 0.0004 * dt));
            }
            game.views.insert(1, view);
        }
        let pose_time = if stale { 1810. } else { 2000. };
        game.input(0, &player_pose(pose_time, 0.5, 0.45, &[(0, 0.5, 0.14)]));
        for dt in [-80_f64, -40., 0., 40., 80.] {
            game.input(
                0,
                &observation(
                    2000. + dt,
                    0.5 + 0.0004 * dt,
                    0.14 - dt.abs() * 0.0005,
                    (dt == 80.).then_some(2000.),
                ),
            );
        }
        game.advance(2500.);
        game.calls[0]
    };
    let handoff = trial(true, false, false);
    assert_eq!(
        (handoff.kind, handoff.score, handoff.effect),
        ("count", 3, Some("face"))
    );
    assert_eq!(trial(false, false, false).kind, "repeat");
    assert_eq!(trial(true, true, false).kind, "repeat");
    assert_eq!(trial(true, false, true).kind, "ignored");
}

#[test]
fn face_sound_requires_a_recent_contact_in_a_voting_view() {
    for (time, effect) in [(1000., Some("face")), (810., None)] {
        let mut game = Game::default();
        game.input(0, &player_pose(time, 0.5, 0.85, &[(0, 0.5, 0.55)]));
        touch(&mut game, 0, 1000., 0.5);
        game.advance(1500.);
        assert_eq!(game.score, 1);
        assert_eq!(game.calls[0].effect, effect);
    }
}

#[test]
fn groin_effect_needs_both_legs_down_and_a_recent_pose() {
    for (pose, effect) in [
        (player_pose(1000., 0.50, 0.526, &[]), Some("groin")),
        (player_pose(1000., 0.50, 0.526, &[(25, 0.5, 0.55)]), None),
        (player_pose(820., 0.50, 0.526, &[]), None),
    ] {
        let mut game = Game::default();
        game.input(0, &pose);
        touch(&mut game, 0, 1000., 0.5);
        game.advance(1500.);
        assert_eq!(game.score, 1);
        assert_eq!(game.calls[0].effect, effect);
    }
}

#[test]
fn a_raised_foot_in_another_view_outweighs_a_projected_hand_or_groin() {
    for pose in [
        player_pose(1000., 0.68, 0.66, &[(15, 0.5, 0.55)]),
        player_pose(1000., 0.50, 0.526, &[]),
    ] {
        let mut game = Game {
            score: 4,
            ..Game::default()
        };
        game.input(0, &pose);
        game.input(1, &player_pose(1000., 0.68, 0.47, &[(27, 0.515, 0.55)]));
        touch(&mut game, 0, 1000., 0.5);
        touch(&mut game, 1, 1000., 0.5);
        game.advance(1500.);
        assert_eq!(game.score, 5);
        assert_eq!(game.calls[0].effect, None);
    }
}

#[test]
fn disjoint_views_require_local_contrast_to_identify_dark_and_light_shirts() {
    let kick = |game: &mut Game, id: u32, t: f64, own: f64, others: &[f64]| {
        let mut pose = player_pose(t, 0.68, 0.47, &[(27, 0.51, 0.55)]);
        if let Observation::Pose { players, .. } = &mut pose {
            players[0].shirt = Some([own; 3]);
            for &value in others {
                let mut teammate = players[0].clone();
                teammate.id += players.len() as i64;
                teammate.shirt = Some([value; 3]);
                for p in &mut teammate.landmarks {
                    p.x -= 0.4;
                }
                players.push(teammate);
            }
        }
        game.input(id, &pose);
        touch(game, id, t, 0.5);
        game.advance(t + 400.);
    };
    for (own, teammates, expected) in [
        (180., &[45., 175.][..], 2), // opposite kits despite a second light shirt
        (45., &[40., 180.][..], 1),  // two dark shirts do not establish a pass
        (100., &[20., 200.][..], 1), // middle shade is ambiguous
        (180., &[][..], 1),          // no local comparison
    ] {
        let mut game = Game {
            team: true,
            ..Game::default()
        };
        kick(&mut game, 0, 1000., 25., &[40., 160.]);
        kick(&mut game, 1, 1800., own, teammates);
        assert_eq!(game.score, expected);
    }
}

#[test]
fn four_angles_and_retransmission_count_once() {
    let mut game = Game::default();
    for (id, delta) in [(0, 0.), (1, 85.), (2, -40.), (3, 170.)] {
        touch(&mut game, id, 1000. + delta, 0.5);
    }
    game.advance(1510.);
    assert_eq!(game.score, 1);
    assert_eq!(game.calls[0].views, 4);
    touch(&mut game, 3, 1170., 0.5);
    game.advance(1800.);
    assert_eq!(game.score, 1);
}

fn high_pass(game: &mut Game, id: u32, at: f64) {
    for frame in -4..=4 {
        let dt = f64::from(frame) * 40.;
        game.input(
            id,
            &observation(at + dt, 0.5 + 0.0007 * dt, 0.16 + 0.000002 * dt * dt, None),
        );
    }
}

#[test]
fn lone_reversal_during_uninterrupted_pass_cannot_change_score_or_block_next_hit() {
    let mut game = Game::default();
    touch(&mut game, 0, 1000., 0.5);
    high_pass(&mut game, 1, 1000.);
    game.advance(1400.);
    assert_eq!(game.calls[0].kind, "ignored");
    assert_eq!(game.score, 0);
    assert!(game.last_time.is_none());
    touch(&mut game, 1, 1600., 0.74);
    game.advance(2050.);
    assert_eq!(game.score, 1);
}

#[test]
fn corroborated_touches_take_precedence_over_a_stray_high_track() {
    let mut game = Game::default();
    touch(&mut game, 0, 1000., 0.5);
    touch(&mut game, 1, 1030., 0.3);
    high_pass(&mut game, 2, 1000.);
    game.advance(1500.);
    assert_eq!(game.score, 1);
    assert_eq!(game.calls[0].views, 2);
}

#[test]
fn a_third_view_overlapping_the_second_vote_is_not_another_point() {
    let mut game = Game::default();
    touch(&mut game, 0, 1000., 0.5);
    touch(&mut game, 1, 1185., 0.5);
    touch(&mut game, 2, 1340., 0.5);
    game.advance(1840.);
    assert_eq!(game.score, 1);
    assert_eq!(game.calls.last().unwrap().kind, "ignored");
    touch(&mut game, 0, 2090., 0.5);
    game.advance(2600.);
    assert_eq!(game.score, 2);
}

#[test]
fn two_frozen_targets_do_not_prove_a_kick() {
    let mut game = Game::default();
    for i in 0..10 {
        let t = 1000. + i as f64 * 50.;
        game.input(
            1,
            &observation(
                t,
                0.5,
                if i % 2 == 0 { 0.25 } else { 0.39 },
                (i == 5).then_some(1150.),
            ),
        );
    }
    game.advance(1900.);
    assert_eq!(game.score, 0);
}

#[test]
fn two_independent_views_can_resolve_a_pass_but_not_a_repeat() {
    let mut game = Game {
        team: true,
        ..Game::default()
    };
    for (time, x, expected) in [(1000., 0.25, 1), (1900., 0.27, 1), (2800., 0.76, 2)] {
        touch(&mut game, 0, time, x);
        touch(&mut game, 1, time + 30., 1. - x);
        game.advance(time + 500.);
        assert_eq!(game.score, expected);
    }
    assert_eq!(game.teachable, None);
    game.reset(3800., "floor", 2);
    let round = game.teachable.unwrap();
    assert_eq!(round.score, 2);
    assert_eq!(round.id, 3800);
    assert!(round.alternatives.iter().all(|n| (1..=3).contains(n)));
    game.undo(4200.);
    assert_eq!(game.teachable, None);
    game.reset(4500., "floor", 2);
    assert_eq!(game.teachable, None);
}

#[test]
fn score_check_requires_an_unedited_team_round() {
    let mut game = Game::default();
    game.adjust(100., 2);
    game.switch_team(true);
    game.reset(200., "reset", 0);
    assert_eq!(game.teachable, None);
    game.adjust(400., 1);
    game.reset(500., "reset", 0);
    assert_eq!(game.teachable, None);
    game.score = 3;
    game.switch_team(false);
    game.switch_team(true);
    game.reset(600., "reset", 0);
    assert_eq!(game.teachable, None);
    game.switch_team(false);
    game.score = 1;
    game.reset(700., "floor", 1);
    assert_eq!(game.teachable, None);
}

#[test]
fn flight_can_outweigh_overlapping_players_but_one_weak_id_switch_cannot() {
    let trial = |widths: &[f64], weak_switch: bool| {
        let mut game = Game {
            team: true,
            score: 1,
            last_time: Some(1000.),
            ..Default::default()
        };
        for (id, &width) in (0..).zip(widths) {
            for frame in 0..=23 {
                let f = f64::from(frame) / 18.;
                let t = 1000. + 50. * f64::from(frame);
                let x = 0.25 + width * f.min(1.);
                let y = if f < 1. {
                    0.72 - 0.8 * f * (1. - f)
                } else {
                    0.72 - 0.6 * (f - 1.)
                };
                game.input(id, &observation(t, x, y, None));
            }
            let x = 0.25 + width;
            game.input(
                id,
                &player_pose(1900., x, 0.5, &[(27, x, 0.72), (28, x, 0.88)]),
            );
            let view = &game.views[&id];
            game.locations.insert(id, view.path[0]);
            game.reports.insert(id, 1000.);
            let mut old = view.contact(view.path[18]).0.unwrap();
            old.pose_time = 1000.;
            old.x = 0.25;
            if weak_switch {
                if id != 0 {
                    continue;
                }
                old.id += 1;
                old.x = 0.05;
                old.distance = 2.;
            }
            game.last.insert(id, old);
        }
        game.decide(
            Pending {
                time: 1900.,
                votes: game.views.keys().map(|&id| (id, 1900.)).collect(),
                upper: false,
            },
            2240.,
        );
        game.calls[0]
    };
    let pass = trial(&[0.4, 0.3, 0.01], false);
    assert_eq!(
        (pass.score, pass.evidence),
        (2, "Pass confirmed by ball flight")
    );
    assert_eq!(trial(&[0.4, 0.01, 0.01], false).kind, "repeat");
    let repeat = trial(&[0.01; 3], true);
    assert_eq!(
        (repeat.score, repeat.evidence),
        (1, "Same position across cameras")
    );
    assert_eq!(trial(&[0.01; 2], true).kind, "count");
}

#[test]
fn manual_end_discards_pending_frames_and_undo_restores_the_score_once() {
    let mut game = Game::default();
    game.adjust(500., 10);
    touch(&mut game, 0, 1000., 0.5);
    game.reset(1240., "reset", 0);
    game.advance(1800.);
    assert_eq!(game.history, [10]);
    assert_eq!(game.score, 0);
    game.undo(2100.);
    game.undo(2300.);
    assert_eq!(game.score, 10);
    assert!(game.history.is_empty());
    assert!(!game.can_undo);
    game.pause(2500.);
    touch(&mut game, 0, 3200., 0.6);
    game.advance(3850.);
    game.pause(4000.);
    game.advance(9100.);
    assert_eq!(game.score, 10);
}

#[test]
fn deadline_tracks_only_recent_voting_poses() {
    let mut game = Game {
        team: true,
        ..Game::default()
    };
    game.pending.push(Pending {
        time: 1000.,
        votes: BTreeMap::from([(1, 1000.)]),
        upper: false,
    });
    let pose = |t| Pose {
        t,
        people: Vec::new(),
    };
    game.views.entry(2).or_default().poses.push_back(pose(800.));
    assert_eq!(game.decision_due(), Some(1340.));
    game.views.entry(1).or_default().poses.push_back(pose(800.));
    assert_eq!(game.decision_due(), Some(1455.));
    game.advance(1340.);
    assert!(game.calls.is_empty());
    game.views.entry(1).or_default().poses.push_back(pose(995.));
    assert_eq!(game.decision_due(), Some(1340.));
    game.advance(1341.);
    assert_eq!(game.decision_due(), None);
}
