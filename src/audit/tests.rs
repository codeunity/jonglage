use super::*;
use std::io::Write;

fn decision(kind: &str, time: f64, score: u32) -> Decision {
    Decision {
        kind: kind.into(),
        time,
        at: time + 340.,
        score,
        views: usize::from(matches!(kind, "count" | "floor")),
    }
}

fn calls(rows: &[(&str, f64, u32)]) -> Trail {
    let mut t = Trail::default();
    for &(k, time, s) in rows {
        t.push(decision(k, time, s));
    }
    t.finish(6000.);
    t
}

#[test]
fn count_reset_and_mode_are_blind_to_automatic_saved_decisions() {
    let mut replay = Replay::default();
    replay
        .apply(Event::Camera {
            camera: 0,
            width: 480,
            height: 480,
            epoch: 1,
            name: String::new(),
            source_order: None,
        })
        .unwrap();
    replay
        .apply(Event::Mode {
            at: 500.,
            team: false,
        })
        .unwrap();
    for (time, y) in [
        (790., 0.27),
        (870., 0.35),
        (940., 0.44),
        (1000., 0.55),
        (1065., 0.42),
        (1130., 0.31),
        (1210., 0.20),
    ] {
        replay
            .apply(Event::Ball {
                camera: 0,
                at: time + 15.,
                time,
                value: Some(Ball {
                    x: 0.25,
                    y,
                    r: 0.022,
                    confidence: 0.82,
                    hit: time == 1130.,
                    hit_time: (time == 1130.).then_some(1000.),
                }),
            })
            .unwrap();
    }
    replay
        .apply(Event::Decision(decision("floor", 1000., 0)))
        .unwrap();
    assert_eq!(replay.game.score, 0);
    replay.apply(Event::Stop { at: 1500. }).unwrap();
    let result = replay.finish(&mut Totals::default()).unwrap();
    assert_eq!(result["countEvents"]["recorded"], 0);
    assert_eq!(result["countEvents"]["replayed"], 1);
    assert_eq!(result["decisionTransitions"]["floor->count"], 1);
    assert_eq!(result["changedDecisions"][0]["replayed"]["timeMs"], 1000);
    assert_eq!(result["changedDecisions"][0]["recorded"]["kind"], "floor");
    assert_eq!(result["medianCallDelayMs"]["replayed"], 340);
    assert_eq!(result["rounds"][0]["replayed"][0]["partial"], true);
}

#[test]
fn manual_controls_use_deltas_and_undo_reopens_the_same_round() {
    let mut replay = Replay::default();
    for (kind, time, score) in [
        ("count", 500., 1),
        ("correction", 1000., 2),
        ("pause", 1500., 2),
        ("resume", 1800., 2),
        ("reset", 2000., 2),
        ("undo", 2200., 2),
        ("correction", 2500., 3),
        ("hand", 3000., 3),
    ] {
        replay
            .apply(Event::Decision(decision(kind, time, score)))
            .unwrap();
    }
    assert_eq!(replay.manual, 7);
    assert!(!replay.game.paused);
    assert_eq!(replay.game.history, [2]);
    let result = replay.finish(&mut Totals::default()).unwrap();
    assert_eq!(result["rounds"].as_array().unwrap().len(), 1);
    assert_eq!(result["rounds"][0]["recorded"][0]["score"], 3);
    assert_eq!(result["rounds"][0]["replayed"][0]["score"], 2);
}

#[test]
fn missing_merged_and_added_rounds_leave_later_comparisons_aligned() {
    let old = calls(&[
        ("count", 220., 1),
        ("floor", 270., 1),
        ("count", 550., 1),
        ("floor", 600., 1),
        ("count", 900., 1),
        ("floor", 950., 1),
        ("count", 3000., 1),
    ]);
    let new = calls(&[
        ("count", 510., 1),
        ("count", 930., 2),
        ("floor", 980., 2),
        ("count", 2000., 1),
        ("floor", 2100., 1),
        ("count", 3070., 1),
    ]);
    let mut totals = Totals::default();
    let report = report::compare(&old, &new, 0., &mut totals);
    let rows = report["rounds"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["status"], "recordedOnly");
    assert_eq!(rows[1]["status"], "splitOrMerged");
    assert_eq!(rows[1]["recorded"].as_array().unwrap().len(), 2);
    assert_eq!(rows[2]["status"], "replayOnly");
    assert_eq!(rows[3]["status"], "equalScore");
    assert_eq!(totals.paired_counts, 3);
}

#[test]
fn timing_sweep_uses_distinct_cameras_and_processing_deadlines() {
    let recorded = calls(&[("count", 2000., 1)]);
    let mut e = Evidence::default();
    e.pose(1, 2010., 2070.);
    e.pose(1, 1950., 2060.);
    e.pose(2, 1940., 2350.);
    e.pose(3, 1939., 2070.);
    e.ball(1, 1990., 2020., true);
    e.ball(2, 1960., 2010., true);
    e.ball(2, 1990., 2110., false);
    let timing = e.sweep(&recorded);
    assert_eq!(timing[0]["twoViewBall"], 1);
    assert_eq!(timing[1]["twoViewBall"], 0);
    assert_eq!(timing[3]["twoViewPose"], 0);
    assert_eq!(timing[4]["twoViewPose"], 1);
}

fn labels(windows: Value) -> Result<Vec<Window>> {
    serde_json::from_value::<Labels>(json!({"version":1,"windows":windows}))?.absolute(0., 5000.)
}

#[test]
fn blind_windows_distinguish_misses_and_false_counts_even_at_equal_total() {
    let labels = labels(json!([
        {"split":"tune","fromMs":0,"toMs":1900,"score":2},
        {"split":"holdout","fromMs":2000,"toMs":4000,"score":2,"touchesMs":[2500,3500]}
    ]))
    .unwrap();
    let trail = calls(&[
        ("count", 800., 1),
        ("floor", 950., 1),
        ("count", 2450., 1),
        ("count", 2580., 2),
    ]);
    let result = super::labels::evaluate(&labels, &trail, &trail).unwrap();
    assert_eq!(result["tune"]["recorded"]["shortBy"], 1);
    assert_eq!(result["tune"]["recorded"]["missedTouches"], 0);
    assert_eq!(result["holdout"]["replayed"]["exact"], 1);
    assert_eq!(result["holdout"]["replayed"]["missedTouches"], 1);
    assert_eq!(result["holdout"]["replayed"]["falseCounts"], 1);
}

#[test]
fn reject_cross_split_leakage_and_inconsistent_annotations() {
    let windows = labels(json!([
        {"split":"tune","fromMs":0,"toMs":1900,"score":1},
        {"split":"holdout","fromMs":2000,"toMs":4000,"score":1}
    ]))
    .unwrap();
    let trail = calls(&[("count", 800., 1), ("count", 2450., 2)]);
    assert!(super::labels::evaluate(&windows, &trail, &trail).is_err());
    assert!(
        labels(json!([{"split":"holdout","fromMs":400,"toMs":800,"score":2,"touchesMs":[700]}]))
            .is_err()
    );
    assert!(
        labels(json!([{"split":"holdout","fromMs":400,"toMs":800,"score":1,"touchesMs":[800]}]))
            .is_err()
    );
}

#[test]
fn directory_prefers_native_zip_and_keeps_carry_in_one_round() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("jonglage-audit-{:x}", getrandom::u64()?));
    fs::create_dir(&dir)?;
    let log = br#"{"at":1000,"type":"start","version":1,"score":0}
{"at":1200,"time":1200,"kind":"correction","score":1,"views":0,"type":"decision"}
{"at":2020,"type":"stop"}
"#;
    let part = dir.join("a.tracking.jsonl");
    let copy = dir.join("copy.tracking.jsonl");
    let path = dir.join("b.zip");
    fs::write(&part, log)?;
    fs::write(&copy, b"{\"at\":2000,\"type\":\"start\",\"version\":1}\n")?;
    let mut zip = zip::ZipWriter::new(File::create(&path)?);
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("private.mp4", options)?;
    zip.write_all(b"ignored video")?;
    zip.start_file("b.tracking.jsonl", options)?;
    zip.write_all(
        br#"{"at":2000,"type":"start","version":1,"score":1}
{"at":2100,"time":2100,"kind":"correction","score":2,"views":0,"type":"decision"}
{"at":2200,"time":2200,"kind":"reset","score":2,"views":0,"type":"decision"}
{"at":2200,"type":"roundEnd","kind":"reset","score":2}
{"at":2300,"type":"stop"}
"#,
    )?;
    drop(zip.finish()?);
    let data = audit(&dir);
    fs::remove_file(path)?;
    fs::remove_file(part)?;
    fs::remove_file(copy)?;
    fs::remove_dir(dir)?;
    let data = data?;
    assert_eq!(data["excludedDuplicateStarts"], 1);
    assert_eq!(data["files"], 2);
    assert_eq!(data["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(data["totals"]["recordedRounds"], 1);
    assert_eq!(data["totals"]["replayScore"], 2);
    assert!(!data.to_string().contains("private"));
    Ok(())
}
