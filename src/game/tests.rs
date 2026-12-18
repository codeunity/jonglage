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
