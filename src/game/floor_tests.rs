use super::*;

fn view(samples: &[(f64, f64, f64)]) -> View {
    View {
        aspect: 1.,
        path: samples
            .iter()
            .map(|&(t, x, y)| Sample {
                t,
                x,
                y,
                r: 0.02,
                confidence: 1.,
            })
            .collect(),
        ..View::default()
    }
}

#[test]
fn incomplete_return_uses_the_same_time_span_as_the_descent() {
    // At 100ms either side, the ball has travelled five radii in y.
    // The longer approach alone would make this look like a weak bounce.
    let camera = view(&[
        (100., 0.4, 0.44),
        (250., 0.45, 0.59),
        (340., 0.48, 0.68),
        (400., 0.5, 0.74),
        (450., 0.52, 0.69),
        (500., 0.54, 0.64),
    ]);
    let arc = camera.arc(camera.path[3], Some(0.75));
    assert!(arc.fall > 2. * arc.rise);
    assert!((arc.matched.0 - arc.matched.1).abs() < 0.01);
    assert!(!Arc::landing(&[arc]));
}

#[test]
fn raised_kick_or_full_return_outweighs_a_single_shrinking_rebound() {
    let camera = view(&[
        (100., 0.3, 0.38),
        (200., 0.4, 0.57),
        (300., 0.5, 0.76),
        (400., 0.6, 0.68),
        (500., 0.7, 0.65),
    ]);
    let bounce = || camera.arc(camera.path[2], Some(0.77));
    assert!(Arc::landing(&[bounce()]));
    assert!(!Arc::landing(&[
        bounce(),
        Arc {
            lifted: true,
            ..Arc::default()
        }
    ]));
    let saved = view(&[
        (100., 0.5, 0.40),
        (200., 0.5, 0.55),
        (300., 0.5, 0.68),
        (400., 0.45, 0.50),
        (500., 0.4, 0.35),
    ]);
    assert!(!Arc::landing(&[
        bounce(),
        saved.arc(saved.path[2], Some(0.83))
    ]));
}

#[test]
fn a_roll_needs_a_connected_descent_into_the_same_patch() {
    let mut camera = view(&[
        (100., 0.3, 0.55),
        (180., 0.32, 0.64),
        (260., 0.36, 0.75),
        (330., 0.4, 0.75),
        (410., 0.44, 0.746),
        (490., 0.49, 0.75),
    ]);
    assert_eq!(camera.rollout(500.), Some(260.));
    camera.frame = 490.;
    let flight = view(&[(285., 0.6, 0.60), (365., 0.55, 0.5), (460., 0.45, 0.39)]);
    let mut game = Game {
        score: 2,
        views: BTreeMap::from([(0, camera), (1, flight)]),
        ..Game::default()
    };
    game.advance(500.);
    assert_eq!(game.score, 2, "another view still sees the ball in flight");
    game.remove(1);
    game.advance(510.);
    assert_eq!(game.score, 0);
    assert_eq!(game.calls[0].time, 260.);
}

#[test]
fn a_disconnected_blue_patch_cannot_inherit_an_older_descent() {
    let camera = view(&[
        (-250., 0.3, 0.55),
        (-150., 0.32, 0.64),
        (260., 0.36, 0.75),
        (330., 0.4, 0.75),
        (410., 0.44, 0.746),
        (490., 0.49, 0.75),
    ]);
    assert!(!camera.descended_to(camera.path[2]));
    assert!(camera.rollout(500.).is_none());
}

#[test]
fn alternating_blue_objects_do_not_establish_a_flight() {
    let camera = view(&[
        (20., 0.4, 0.42),
        (60., 0.4, 0.53),
        (100., 0.4, 0.42),
        (140., 0.4, 0.53),
    ]);
    assert!(!camera.flying(0.));
}

#[test]
fn small_jitter_does_not_keep_a_finished_rally_alive_but_repeats_do() {
    let mut camera = View {
        aspect: 1.,
        ..View::default()
    };
    let ball = |y| Ball {
        x: 0.5,
        y,
        r: 0.02,
        confidence: 1.,
        hit: false,
        hit_time: None,
    };
    for i in 1..=12 {
        let jitter = if i % 2 == 0 { 0.51 } else { 0.48 };
        assert!(!camera.observe(i as f64 * 40., &ball(jitter)).0);
    }
    camera.observe(520., &ball(0.45));
    assert!(camera.observe(560., &ball(0.39)).0);
    let mut game = Game {
        score: 3,
        motion: Some(560.),
        last_time: Some(2900.),
        ..Game::default()
    };
    camera.frame = 4000.;
    game.views.insert(0, camera);
    game.advance(4000.);
    assert_eq!(game.score, 3);
    game.views.get_mut(&0).unwrap().frame = 6000.;
    game.advance(6000.);
    assert_eq!(game.score, 0);
    assert_eq!(game.calls.last().unwrap().kind, "lost");
}
