use super::*;

#[test]
fn mid_round_rotation_shows_the_score_without_inventing_earlier_touches() {
    let rows = br#"{"type":"start","source":"Jonglage desktop","score":16}
{"type":"camera","camera":1,"name":"Phone 1","width":480,"height":270,"epoch":1}
{"type":"ball","time":1000,"camera":1,"value":null}
{"type":"decision","time":2200,"kind":"count","score":17}
{"type":"decision","time":3200,"kind":"count","score":18}
{"type":"decision","time":4000,"kind":"count","score":19}
{"type":"decision","time":4300,"kind":"floor","score":19}
{"type":"decision","time":5450,"kind":"count","score":1}
{"type":"ball","time":5500,"camera":1,"value":null}
"#;
    let clips = read_log(rows.as_slice()).unwrap();
    let rounds = &clips[0].rallies;
    assert_eq!(rounds.len(), 2);
    assert_eq!(rounds[0].start, 1000.);
    assert_eq!(rounds[0].points, [2200., 3200., 4000.]);
    assert_eq!(rounds[0].score_at(1000.), "16 of 19 touches");
    assert_eq!(rounds[0].score_at(3300.), "18 of 19 touches");
    assert_eq!(rounds[0].score_at(4250.), "19 touches");
    assert_eq!(rounds[1].score_at(5500.), "1 touch so far");
    assert_eq!(rounds[1].carried, 0);
}

#[test]
fn a_continuation_can_end_before_the_next_count_and_survive_undo() {
    let rows = br#"{"type":"start","source":"Jonglage desktop","score":10}
{"type":"camera","camera":0,"name":"Laptop","width":480,"height":270,"epoch":1}
{"type":"ball","time":1000,"camera":0,"value":null}
{"type":"decision","time":1100,"kind":"floor","score":10}
{"type":"decision","time":1200,"kind":"undo","score":10}
{"type":"decision","time":1400,"kind":"correction","score":9}
{"type":"decision","time":1900,"kind":"reset","score":9}
{"type":"ball","time":2000,"camera":0,"value":null}
"#;
    let clips = read_log(rows.as_slice()).unwrap();
    let rounds = &clips[0].rallies;
    assert_eq!(rounds.len(), 1);
    assert_eq!(rounds[0].total(), 9);
    assert!(rounds[0].points.is_empty());
    assert_eq!(rounds[0].stop, 1900.);
}

fn take(name: &str, group: usize, times: &[f64]) -> Clip {
    Clip {
        name: name.into(),
        angle_group: Some(group),
        frames: times
            .iter()
            .map(|&t| Frame {
                t,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn same_clock_for_late_or_partial_angles_and_independent_takes() {
    let mut replay = Replay::default();
    replay.archive.clips = vec![
        take("Phone 2", 0, &[180., 500.]),
        take("Laptop", 0, &[100., 145., 800.]),
        take("Phone 1", 1, &[60., 160.]),
    ];
    replay.select(Some(Source::Saved(0)));
    assert!(replay.panel.compare);
    assert_eq!(replay.bounds(), Some((100., 800.)));
    assert_eq!(replay.time, 100.);
    replay.playing = false;
    replay.time = 760.;
    replay.select(Some(Source::Saved(1)));
    replay.select(Some(Source::Saved(0)));
    assert!(!replay.panel.compare && !replay.playing);
    assert_eq!(replay.time, 760.);
    assert_eq!(replay.current().unwrap().sample_at(replay.time), None);
    replay.select(Some(Source::Saved(2)));
    assert_eq!(replay.bounds(), Some((60., 160.)));
    assert_eq!(replay.time, 60.);
    assert!(replay.playing && !replay.panel.compare);
}

#[test]
fn desktop_reconnects_keep_one_angle_with_a_gap_and_both_source_ids() {
    let header = br#"{"type":"start","source":"Jonglage desktop"}
"#;
    let log=br#"{"type":"camera","camera":0,"sourceOrder":10,"name":"Phone 2","width":480,"height":270,"epoch":1}
{"type":"ball","time":1000,"camera":0,"value":null}
{"type":"decision","time":1020,"kind":"count","score":1}
{"type":"decision","time":1200,"kind":"reset","score":0}
{"type":"camera","camera":1,"sourceOrder":55,"name":"Phone 2","width":480,"height":270,"epoch":1}
{"type":"ball","time":2000,"camera":1,"value":null}
{"type":"camera","camera":2,"sourceOrder":63,"name":"Phone 3","width":480,"height":270,"epoch":1}
{"type":"ball","time":2100,"camera":2,"value":null}
"#;
    let clips = read_log(header.as_slice().chain(log.as_slice())).unwrap();
    assert_eq!(clips.len(), 2);
    let joined = clips.iter().find(|c| c.short_name() == "Phone 2").unwrap();
    assert_eq!(joined.camera_ids, [10, 55]);
    assert!(joined.frames[1].cut);
    assert_eq!(joined.sample_at(1500.), None);
    assert_eq!(joined.sample_at(2000.), Some(1));
    for c in &clips {
        assert_eq!(c.rallies.len(), 1);
        assert_eq!(c.rallies[0].score_at(1150.), "1 touch");
    }
    // A foreign recording has no guarantee that a label is a device identity.
    assert_eq!(read_log(log.as_slice()).unwrap().len(), 3);
    let simultaneous = vec![
        take("Phone 3", 0, &[5., 100.]),
        take("Phone 3", 0, &[81., 110.]),
    ];
    assert_eq!(join_reconnections(simultaneous).len(), 2);
}

#[test]
fn switching_from_room_to_compare_preserves_current_round_and_clock() {
    let mut replay = Replay::default();
    let mut room = take("Room", 0, &[100., 900.]);
    room.fused = true;
    room.rallies = vec![Rally {
        start: 500.,
        stop: 900.,
        points: vec![650., 750.],
        carried: 0,
        unfinished: false,
    }];
    replay.archive.clips = vec![
        room,
        take("Laptop", 0, &[100., 900.]),
        take("Phone", 0, &[150., 800.]),
    ];
    replay.select(Some(Source::Saved(0)));
    assert!(!replay.panel.compare);
    replay.jump_round(0);
    assert_eq!(
        replay.current().unwrap().rallies[0].score_at(690.),
        "1 of 2 touches"
    );
    replay.advance(1000., replay.bounds().unwrap());
    assert_eq!(replay.time, 500.);
    replay.panel.compare = true;
    replay.advance(1016., replay.bounds().unwrap());
    assert_eq!(replay.time, 516.);
    replay.select(Some(Source::Saved(2)));
    assert!(replay.playing && !replay.panel.compare);
    assert_eq!(replay.time, 516.);
}
